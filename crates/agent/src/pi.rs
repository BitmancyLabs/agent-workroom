//! Pi (github.com/earendil-works/pi, MIT), the minimal open-source coding agent, and launchers built on it: how an
//! install is found, and how it is started in the sandbox.
//!
//! Pi does not speak the Agent Client Protocol itself. pi-acp (github.com/svkozak/pi-acp, MIT), the adapter editors
//! use for it, does: it speaks ACP on its standard input and output and starts `LAUNCHER --mode rpc` for each
//! conversation, the launcher named by `PI_ACP_PI_COMMAND`. Workroom starts that adapter, unmodified, with the
//! account's launcher: Pi's own `pi`, or a launcher of the person's that starts Pi with extensions of its own.
//!
//! An install is three things: the launcher, the adapter, and the JavaScript runtime that runs them (Node.js or
//! Bun, the one the launcher's first line names; it runs the adapter too). Each script is shown read-only with the
//! folder of the package it belongs to, at its own path, and the runtime by itself; nothing else of the home folder
//! is. No folder that holds a file Pi or a provider keeps keys in (`.env`, `auth.json`) is shown, and Pi's own
//! folder (`~/.pi`, where its sign-ins are) is a private folder for every agent (`entry/`).
//!
//! Pi runs on the account's model server. Workroom writes Pi's model list for the session (`models.json`, one
//! provider named [`PROVIDER`] with the account's model) and makes it the default (`settings.json`), and sets the
//! `PI_LOCAL_*` variables a launcher's local-model extension reads ([`server_env`]).
//!
//! The adapter is told a conversation's tool servers (`mcpServers`) and passes none on. So Workroom hands the task's
//! tools to Pi itself, with an extension of its own that starts each server that is a program ([`tools_files`]).

use std::path::{Path, PathBuf};

/// The adapter's program, looked for on PATH.
pub const ADAPTER: &str = "pi-acp";

/// The name of the provider in the model list Workroom writes for Pi.
pub const PROVIDER: &str = "workroom";

/// Where the sandbox shows the files that give Pi the task's tools ([`tools_files`]), read-only.
pub const FENCED_TOOLS_DIR: &str = "/opt/workroom/pi";
/// The launcher the adapter starts when there are tools: the account's own, told to load the extension too.
const LAUNCH_FILE: &str = "launch";
const EXTENSION_FILE: &str = "workroom-tools.mjs";
const SERVERS_FILE: &str = "servers.json";
const EXTENSION: &str = include_str!("pi_tools.mjs");

/// What the extension tells the adapter where a message of the model's begins, and where it ends. pi-acp sends its own
/// notes ("Context nearing limit, running automatic compaction...") as parts of the answer with nothing to tell them
/// by, so what comes between two messages is known to be the program's only by these.
pub const MESSAGE_BEGINS: &str = "workroom: the model writes";
pub const MESSAGE_ENDS: &str = "workroom: the model has written";
/// How the extension's line begins that says what one request to the model used; the numbers follow, as JSON.
pub const MODEL_USED: &str = "workroom: the model used";
/// Set by [`LAUNCH_FILE`] where the adapter marks what an extension says, so the lines above can be told from
/// words. An older adapter would show them.
const MARKS: &str = "WORKROOM_MARKS_MESSAGES";
/// The first pi-acp that marks it (`_meta.piAcp.notify`).
const MARKS_SINCE: [u32; 3] = [0, 0, 32];

/// The runtimes a launcher may name on its first line. Bun runs a Node.js script too, so the adapter runs on the
/// launcher's runtime.
const RUNTIMES: [&str; 2] = ["node", "bun"];

/// The longest first line of a script that is read.
const MAX_HEAD: usize = 512;

/// A Pi install, as found from its launcher and the adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Install {
    /// The launcher, by its real path: what the adapter starts with `--mode rpc`.
    pub launcher: PathBuf,
    /// The adapter's script, by its real path.
    pub adapter: PathBuf,
    /// The runtime that runs both, by its real path. It is shown by itself, at its own path, and its folder is put
    /// first on PATH in the sandbox, where the launcher's `#!/usr/bin/env` finds it.
    pub runtime: PathBuf,
    /// The folders shown read-only, each at its own path: the launcher's package and the adapter's.
    pub folders: Vec<PathBuf>,
    /// The home folder and the places kept out that it was found with, to check its folders again with
    /// ([`Install::problem_now`]).
    pub home: PathBuf,
    pub private: Vec<PathBuf>,
}

impl Install {
    /// The words after [`Install::runtime`] that start the adapter.
    pub fn args(&self) -> Vec<String> {
        vec![self.adapter.to_string_lossy().into_owned()]
    }

    /// Is the runtime Bun?
    pub fn on_bun(&self) -> bool {
        self.runtime.file_name().is_some_and(|n| n == "bun")
    }

    /// The runtime's folder, first on PATH in the sandbox.
    pub fn runtime_dir(&self) -> PathBuf {
        self.runtime
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("/"))
    }

    /// The variables that start the adapter with this launcher, and keep a Bun runtime from writing compiled files
    /// beside what it runs. `with_tools`: the launcher of [`Install::tools_files`] in its place.
    pub fn env(&self, with_tools: bool) -> Vec<(&'static str, String)> {
        let launcher = if with_tools {
            format!("{FENCED_TOOLS_DIR}/{LAUNCH_FILE}")
        } else {
            self.launcher.to_string_lossy().into_owned()
        };
        let mut out = vec![("PI_ACP_PI_COMMAND", launcher)];
        if self.on_bun() {
            out.push(("BUN_RUNTIME_TRANSPILER_CACHE_PATH", "0".into()));
        }
        out
    }

    /// Whether the adapter marks what an extension says, by its version. One that does not say its version is taken
    /// for an older one.
    fn marks_notices(&self) -> bool {
        let package = self
            .adapter
            .ancestors()
            .skip(1)
            .map(|dir| dir.join("package.json"))
            .find(|file| file.is_file());
        let version = package
            .and_then(|file| std::fs::read(file).ok())
            .and_then(|text| serde_json::from_slice::<serde_json::Value>(&text).ok())
            .filter(|json| json["name"] == ADAPTER)
            .and_then(|json| json["version"].as_str().map(str::to_string));
        version.is_some_and(|v| {
            let numbers: Vec<u32> = v
                .split(['.', '-', '+'])
                .take(3)
                .map_while(|n| n.parse().ok())
                .collect();
            numbers.len() == 3 && numbers[..] >= MARKS_SINCE[..]
        })
    }

    /// The files that give Pi the tools of `servers`, for the folder it finds at `dir` ([`FENCED_TOOLS_DIR`] in a
    /// sandbox): each one's name, what it holds, and whether it is a program. `servers` are the ones that are programs, as
    /// [`crate::mcp::acp_servers`] gives them.
    ///
    /// The launcher is the account's with one more extension, named on its command line (`-e`), which Pi loads even
    /// where a launcher turns off the extensions Pi finds by itself. Only a conversation is given it (`--mode`): the
    /// adapter also starts the launcher to ask its version.
    pub fn tools_files(
        &self,
        servers: &[serde_json::Value],
        dir: &str,
    ) -> [(&'static str, String, bool); 3] {
        let quoted = |word: &str| word.replace('\'', "'\\''");
        let launcher = quoted(&self.launcher.to_string_lossy());
        let extension = quoted(&format!("{dir}/{EXTENSION_FILE}"));
        let marks = if self.marks_notices() {
            format!("export {MARKS}=1\n")
        } else {
            String::new()
        };
        let launch = format!(
            "#!/bin/sh\n\
             {marks}\
             case \" $* \" in\n\
             *\" --mode \"*) exec '{launcher}' \"$@\" -e '{extension}' ;;\n\
             *) exec '{launcher}' \"$@\" ;;\n\
             esac\n"
        );
        [
            (LAUNCH_FILE, launch, true),
            (EXTENSION_FILE, EXTENSION.to_string(), false),
            (
                SERVERS_FILE,
                serde_json::Value::from(servers).to_string(),
                false,
            ),
        ]
    }

    /// What is shown by its one file: the runtime, and what of the install lies in `/usr/local/bin`, the one folder of
    /// `/usr` the sandbox hides: a script, and the name a script's first line finds the runtime by.
    fn files(&self) -> Vec<PathBuf> {
        let hidden = Path::new(crate::entry::UNSHOWN_SYSTEM_DIR);
        let mut files = vec![self.runtime.clone()];
        files.extend(
            RUNTIMES
                .map(|name| hidden.join(name))
                .into_iter()
                .filter(|f| *f != self.runtime && crate::entry::settled(f) == self.runtime),
        );
        files.extend(
            [&self.launcher, &self.adapter]
                .into_iter()
                .filter(|f| f.starts_with(hidden))
                .cloned(),
        );
        files
    }

    /// Why one of [`Install::files`] may not be shown, or `None`.
    fn file_problem(&self) -> Option<String> {
        self.files()
            .iter()
            .find_map(|f| crate::shown::file_problem(f, &self.home, &self.private))
    }

    /// The read-only binds that show the install (source, destination: the same): its folders, and its files.
    pub fn binds(&self) -> Vec<(String, String)> {
        crate::shown::binds(&self.folders, self.files())
    }

    /// Why the install may not be shown now, or `None`: asked before every turn, since the install is found once,
    /// when the settings are read, and its folders are bound by their paths each time.
    pub fn problem_now(&self) -> Option<String> {
        let unusable = |why: String| {
            format!(
                "Pi's install cannot be shown to the agent now: {why}. Put it right, or start the item on another account"
            )
        };
        for file in [&self.launcher, &self.adapter, &self.runtime] {
            if !file.is_file() {
                return Some(unusable(format!(
                    "{} is not there any more",
                    file.display()
                )));
            }
        }
        for f in &self.folders {
            if !f.is_dir() {
                return Some(unusable(format!("{} is not a folder", f.display())));
            }
            if let Some(why) = folder_problem(f, &self.home, &self.private) {
                return Some(unusable(why));
            }
        }
        self.file_problem().map(unusable)
    }
}

/// The runtime a script's first line names (`#!/usr/bin/env node`, `#!/usr/bin/env bun`, or a path to either), or
/// why it is not one Workroom takes.
pub fn runtime_of(script: &Path) -> Result<String, String> {
    let mut head = [0u8; MAX_HEAD];
    let n = std::fs::File::open(script)
        .and_then(|mut f| std::io::Read::read(&mut f, &mut head))
        .map_err(|e| format!("{} cannot be read: {e}", script.display()))?;
    let line = std::str::from_utf8(&head[..n])
        .ok()
        .and_then(|t| t.strip_prefix("#!"))
        .and_then(|t| t.lines().next())
        .ok_or_else(|| {
            format!(
                "{} is not a script that names its runtime on its first line",
                script.display()
            )
        })?;
    let mut words = line.split_whitespace();
    let first = words.next().unwrap_or("");
    let runner = if first.ends_with("/env") {
        words.find(|w| !w.starts_with('-')).unwrap_or("")
    } else {
        first
    };
    let name = Path::new(runner)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if !RUNTIMES.contains(&name.as_str()) {
        return Err(format!(
            "{} is run by `{runner}`; a Pi launcher is run by node or bun",
            script.display()
        ));
    }
    Ok(runner.to_string())
}

/// The folder of the package a script belongs to. When the folder above its `bin` or `dist`, else its own folder,
/// keeps a `node_modules`, that is it, with a `package.json` or without. Otherwise the package whose `package.json`
/// says so ([`package_by_json`]), however deep in it the script lies, and that first folder when there is none. When
/// the package keeps no `node_modules` of its own and lies in one (a package installed beside its dependencies),
/// that `node_modules` folder, where the dependencies are.
pub fn package_of(script: &Path) -> Option<PathBuf> {
    let dir = script.parent()?;
    let near = if dir.file_name().is_some_and(|n| n == "bin" || n == "dist") {
        dir.parent()?
    } else {
        dir
    };
    if near.join("node_modules").is_dir() {
        return Some(near.to_path_buf());
    }
    let package = package_by_json(script, near).unwrap_or(near);
    if package.join("node_modules").is_dir() {
        return Some(package.to_path_buf());
    }
    Some(modules_around(package).unwrap_or(package).to_path_buf())
}

/// The `node_modules` folder that `package` is installed in (`node_modules/NAME` or `node_modules/@SCOPE/NAME`).
fn modules_around(package: &Path) -> Option<&Path> {
    let is_modules = |p: &&Path| p.file_name().is_some_and(|n| n == "node_modules");
    let up = package.parent()?;
    if is_modules(&up) {
        return Some(up);
    }
    let scope = up.file_name()?.to_string_lossy().starts_with('@');
    up.parent().filter(|m| scope && is_modules(m))
}

/// The package above `near` (the script's own folder, or the one above its `bin` or `dist`) that its `package.json`
/// shows the script to be part of. In a `node_modules`, that is the package installed there, never a folder further
/// up. Anywhere else a `package.json` further up proves nothing (people have one in their home folder): it counts
/// only when it is the nearest one with a name, its `bin` names this very script, and its dependencies are beside it.
fn package_by_json<'a>(script: &Path, near: &'a Path) -> Option<&'a Path> {
    if let Some(installed) = near.ancestors().find(|a| modules_around(a).is_some()) {
        return Some(installed).filter(|p| p.join("package.json").is_file());
    }
    let (package, json) = near.ancestors().find_map(|a| {
        let text = std::fs::read(a.join("package.json")).ok()?;
        let json: serde_json::Value = serde_json::from_slice(&text).ok()?;
        json["name"].is_string().then_some((a, json))
    })?;
    let script = std::fs::canonicalize(script).ok()?;
    let is_script = |v: &serde_json::Value| {
        v.as_str()
            .and_then(|p| std::fs::canonicalize(package.join(p)).ok())
            .is_some_and(|p| p == script)
    };
    let bin = &json["bin"];
    let named = is_script(bin) || bin.as_object().is_some_and(|m| m.values().any(is_script));
    (named && package.join("node_modules").is_dir()).then_some(package)
}

/// Do the words of a Pi that did not start say that a module it needs is not there? Node.js and Bun both say it so,
/// of a module and of a package.
pub fn says_part_missing(words: &str) -> bool {
    ["Cannot find module", "Cannot find package"]
        .iter()
        .any(|w| words.contains(w))
}

/// Why `folder` may not be shown to the agent, or `None`: Pi's install has no rule beside those for every agent's.
pub(crate) fn folder_problem(folder: &Path, home: &Path, private: &[PathBuf]) -> Option<String> {
    crate::shown::folder_problem(folder, home, private, |_| None)
}

/// The install the launcher at `launcher` (a real path) starts, with the adapter at `adapter` (a real path), each
/// found on PATH by the caller. `find_program` finds a runtime named by a script's first line, as on PATH. `home` is
/// the person's home folder; `private` the places [`folder_problem`] keeps out.
pub fn find(
    launcher: &Path,
    adapter: Option<&Path>,
    home: &Path,
    private: &[PathBuf],
    find_program: &dyn Fn(&str) -> Option<PathBuf>,
) -> Result<Install, String> {
    let launcher = std::fs::canonicalize(launcher)
        .map_err(|e| format!("Pi's launcher {} cannot be found: {e}", launcher.display()))?;
    let adapter = adapter.ok_or_else(|| {
        format!(
            "no `{ADAPTER}` program was found on PATH: Workroom speaks to Pi through it. Install it with \
             `npm install -g {ADAPTER}`"
        )
    })?;
    let adapter = std::fs::canonicalize(adapter)
        .map_err(|e| format!("{ADAPTER} {} cannot be found: {e}", adapter.display()))?;
    let runner = runtime_of(&launcher)?;
    // The adapter must be a script a Pi launcher's runtime can run too.
    runtime_of(&adapter).map_err(|why| format!("{why} (the {ADAPTER} adapter)"))?;
    let runtime = find_program(&runner)
        .and_then(|p| std::fs::canonicalize(p).ok())
        .ok_or_else(|| {
            format!(
                "`{runner}`, which runs Pi's launcher {}, was not found on PATH",
                launcher.display()
            )
        })?;
    if !runtime.is_file() {
        return Err(format!("{} is not a program", runtime.display()));
    }
    let mut folders = Vec::new();
    for script in [&launcher, &adapter] {
        let package = package_of(script)
            .ok_or_else(|| format!("{} lies in no folder Workroom can show", script.display()))?;
        if !folders.iter().any(|f: &PathBuf| package.starts_with(f)) {
            folders.retain(|f: &PathBuf| !f.starts_with(&package));
            folders.push(package);
        }
    }
    for f in &folders {
        if let Some(why) = folder_problem(f, home, private) {
            return Err(format!(
                "Pi's install cannot be shown to the agent: {why}. Install it apart from your keys and settings"
            ));
        }
    }
    let install = Install {
        launcher,
        adapter,
        runtime,
        folders,
        home: home.to_path_buf(),
        private: private.to_vec(),
    };
    match install.file_problem() {
        Some(why) => Err(format!("Pi's install cannot be shown to the agent: {why}")),
        None => Ok(install),
    }
}

/// The variables a launcher's local-model extension reads for the account's server, as the sandbox reaches it
/// (`base_url`, with `/v1`): the address, the model, a placeholder for a key, and, when the account says the model's
/// size, that size and the longest reply to ask for ([`longest_reply`]). Pi itself reads the model list Workroom
/// writes ([`models_json`]); these are for a launcher that brings a provider extension of its own in place of that
/// list.
pub fn server_env(
    server: &crate::server::ModelServer,
    base_url: &str,
) -> Vec<(&'static str, String)> {
    let mut out = vec![
        ("PI_LOCAL_BASE_URL", format!("{base_url}/v1")),
        ("PI_LOCAL_MODEL", server.model.clone()),
        ("PI_LOCAL_API_KEY", server.placeholder().to_string()),
    ];
    if let Some(tokens) = server.context_tokens {
        out.push(("PI_LOCAL_CTX", tokens.to_string()));
        out.push((
            "PI_LOCAL_MAX_TOKENS",
            longest_reply(tokens.get()).to_string(),
        ));
    }
    out
}

/// The longest reply Pi asks for when a model list names no other, in tokens.
const PI_LONGEST_REPLY: u32 = 16_384;

/// The longest reply a launcher's provider is told to ask for, in tokens, its thinking included: what Pi itself asks
/// for, or a quarter of a small model's size, so the conversation keeps the rest. Left to itself a provider may stop
/// far sooner (at 4,096), which cuts a thinking model off before it has written a word.
fn longest_reply(context_tokens: u32) -> u32 {
    (context_tokens / 4).min(PI_LONGEST_REPLY)
}

/// Pi's model list for the session (`~/.pi/agent/models.json`): one provider, [`PROVIDER`], at the account's server
/// as the sandbox reaches it, with the account's model and its size when the account says it, over the OpenAI chat
/// API that llama.cpp, vLLM, Ollama and LM Studio serve. The key is a placeholder, which makes the model one Pi can
/// use; the server ignores it, or is sent the account's password in its place by the proxy.
pub fn models_json(server: &crate::server::ModelServer, base_url: &str) -> String {
    let mut model = serde_json::json!({"id": server.model});
    if let Some(tokens) = server.context_tokens {
        model["contextWindow"] = serde_json::json!(tokens.get());
    }
    let list = serde_json::json!({"providers": {PROVIDER: {
        "baseUrl": format!("{base_url}/v1"),
        "api": "openai-completions",
        "apiKey": server.placeholder(),
        "models": [model],
    }}});
    serde_json::to_string_pretty(&list).unwrap_or_default() + "\n"
}

/// Pi's settings for the session (`~/.pi/agent/settings.json`): the account's model as the default, and no start-up
/// summary, which the adapter would otherwise send as the first words of the agent's reply.
pub fn settings_json(server: &crate::server::ModelServer) -> String {
    let settings = serde_json::json!({
        "defaultProvider": PROVIDER,
        "defaultModel": server.model,
        "quietStartup": true,
    });
    serde_json::to_string_pretty(&settings).unwrap_or_default() + "\n"
}

/// Where Workroom writes Pi's files in the agent's own (home) folder, relative to it.
pub const MODELS_FILE: &str = ".pi/agent/models.json";
pub const SETTINGS_FILE: &str = ".pi/agent/settings.json";

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn server(context: Option<u32>) -> crate::server::ModelServer {
        let mut s = crate::server::ModelServer::parse("http://192.0.2.7:8080", "qwen-4").unwrap();
        s.context_tokens = context.and_then(std::num::NonZeroU32::new);
        s
    }

    #[test]
    fn a_launcher_names_its_runtime_on_its_first_line() {
        let dir = testdir::TestDir::new("pi", "runtime");
        let p = dir.path().join("pi");
        for (head, want) in [
            ("#!/usr/bin/env node\n", Ok("node")),
            ("#!/usr/bin/env -S bun --smol\n", Ok("bun")),
            ("#!/opt/node22/bin/node\n", Ok("/opt/node22/bin/node")),
        ] {
            write(&p, head);
            assert_eq!(runtime_of(&p).as_deref(), want.map(|s: &str| s), "{head}");
        }
        for head in [
            "#!/bin/sh\n",
            "#!/usr/bin/env python3\n",
            "no first line of a script",
        ] {
            write(&p, head);
            assert!(runtime_of(&p).is_err(), "{head}");
        }
    }

    #[test]
    fn a_scripts_package_is_the_folder_above_its_bin_or_dist() {
        let dir = testdir::TestDir::new("pi", "package");
        let base = dir.path();
        // A checkout with its own packages, and a package that keeps its dependencies (an npm install -g).
        write(&base.join("launcher/bin/pi-launch"), "#!/usr/bin/env bun\n");
        std::fs::create_dir_all(base.join("launcher/node_modules")).unwrap();
        assert_eq!(
            package_of(&base.join("launcher/bin/pi-launch")),
            Some(base.join("launcher"))
        );
        write(
            &base.join("lib/node_modules/pi-acp/dist/index.js"),
            "#!/usr/bin/env node\n",
        );
        std::fs::create_dir_all(base.join("lib/node_modules/pi-acp/node_modules")).unwrap();
        assert_eq!(
            package_of(&base.join("lib/node_modules/pi-acp/dist/index.js")),
            Some(base.join("lib/node_modules/pi-acp"))
        );
        // A package installed beside its dependencies: the node_modules folder that holds them, scoped or not.
        write(
            &base.join("local/node_modules/pi-acp/dist/index.js"),
            "#!/usr/bin/env node\n",
        );
        assert_eq!(
            package_of(&base.join("local/node_modules/pi-acp/dist/index.js")),
            Some(base.join("local/node_modules"))
        );
        write(
            &base.join("local/node_modules/@s/pi/dist/cli.js"),
            "#!/usr/bin/env node\n",
        );
        assert_eq!(
            package_of(&base.join("local/node_modules/@s/pi/dist/cli.js")),
            Some(base.join("local/node_modules"))
        );
    }

    const PI: &str = "node_modules/@earendil-works/pi-coding-agent";

    /// Pi as npm installs it in `at` (`lib` for `-g`), its program at `program`; `own`: its dependencies are in its
    /// own `node_modules`, not beside it. Returns the program.
    fn npm_pi(at: &Path, program: &str, own: bool) -> PathBuf {
        let pi = at.join(PI);
        write(
            &pi.join("package.json"),
            &format!(
                r#"{{"name": "@earendil-works/pi-coding-agent", "type": "module", "bin": {{"pi": "{program}"}}}}"#
            ),
        );
        write(&pi.join("dist/index.js"), "");
        write(&pi.join(program), "#!/usr/bin/env node\n");
        let modules = if own {
            pi.join("node_modules")
        } else {
            at.join("node_modules")
        };
        write(&modules.join("jiti/package.json"), r#"{"name": "jiti"}"#);
        pi.join(program)
    }

    #[test]
    fn pi_is_found_by_its_package_wherever_its_program_lies_in_it() {
        let dir = testdir::TestDir::new("pi", "npm");
        let home = std::fs::canonicalize(dir.path()).unwrap();
        // A package.json in the home folder, as people have one, and a node_modules beside it.
        write(&home.join("package.json"), r#"{"name": "me"}"#);
        write(
            &home.join("node_modules/x/package.json"),
            r#"{"name": "x"}"#,
        );
        for (n, program) in ["dist/bundle/cli.js", "dist/cli.js", "out/a/b/pi.js"]
            .into_iter()
            .enumerate()
        {
            let global = home.join(format!("npm{n}/lib"));
            let cli = npm_pi(&global, program, true);
            assert_eq!(package_of(&cli), Some(global.join(PI)), "-g {program}");
            // Some packages say in a small package.json without a name how the files of one folder are read.
            write(
                &global.join(PI).join("dist/package.json"),
                r#"{"type": "module"}"#,
            );
            assert_eq!(package_of(&cli), Some(global.join(PI)), "-g {program}");
            let local = home.join(format!("local{n}"));
            write(&local.join("package.json"), r#"{"name": "local"}"#);
            let cli = npm_pi(&local, program, false);
            assert_eq!(
                package_of(&cli),
                Some(local.join("node_modules")),
                "{program}"
            );
        }
        // Found from the link npm makes, with the adapter beside it: only the two packages are shown.
        let bin = home.join("npm0/bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::os::unix::fs::symlink(format!("../lib/{PI}/dist/bundle/cli.js"), bin.join("pi"))
            .unwrap();
        let acp = home.join("npm0/lib/node_modules/pi-acp");
        write(&acp.join("dist/index.js"), "#!/usr/bin/env node\n");
        std::fs::create_dir_all(acp.join("node_modules")).unwrap();
        let node = home.join("tools/node");
        write(&node, "\x7fELF");
        let find_pi = || {
            find(
                &bin.join("pi"),
                Some(&acp.join("dist/index.js")),
                &home,
                &[],
                &|_| Some(node.clone()),
            )
        };
        let pi = home.join("npm0/lib").join(PI);
        assert_eq!(find_pi().unwrap().folders, vec![pi.clone(), acp.clone()]);
        // The whole package is shown, so the whole package is looked through for keys.
        write(&pi.join("docs/.env"), "KEY=x\n");
        assert!(find_pi().unwrap_err().contains(".env"));
    }

    #[test]
    fn a_launcher_of_ones_own_shows_its_checkout_and_nothing_further_up() {
        let dir = testdir::TestDir::new("pi", "checkout");
        let home = std::fs::canonicalize(dir.path()).unwrap();
        write(&home.join("package.json"), r#"{"name": "me"}"#);
        write(
            &home.join("node_modules/x/package.json"),
            r#"{"name": "x"}"#,
        );
        let script = |path: &str| {
            write(&home.join(path), "#!/usr/bin/env node\n");
            home.join(path)
        };
        // CHECKOUT/bin/NAME with CHECKOUT/node_modules: the checkout, whatever package.json there is.
        let launch = script("src/launch/bin/pi-launch");
        let checkout = home.join("src/launch");
        std::fs::create_dir_all(checkout.join("node_modules")).unwrap();
        assert_eq!(package_of(&launch), Some(checkout.clone()));
        write(&checkout.join("bin/package.json"), r#"{"name": "inner"}"#);
        assert_eq!(package_of(&launch), Some(checkout.clone()));
        write(&checkout.join("package.json"), r#"{"name": "launch"}"#);
        assert_eq!(package_of(&launch), Some(checkout.clone()));
        // A launcher that needs nothing beside it: its own folder, not the project or the home folder above it.
        assert_eq!(
            package_of(&script("tools/pi/launch.js")),
            Some(home.join("tools/pi"))
        );
        let deep = script("src/launch/out/js/launch.js");
        assert_eq!(package_of(&deep), Some(checkout.join("out/js")));
        // The checkout says that this is its program (a package.json without a name on the way says nothing).
        write(&checkout.join("out/package.json"), r#"{"type": "module"}"#);
        for bin in [
            r#""./out/js/launch.js""#,
            r#"{"launch": "out/js/launch.js"}"#,
        ] {
            write(
                &checkout.join("package.json"),
                &format!(r#"{{"name": "launch", "bin": {bin}}}"#),
            );
            assert_eq!(package_of(&deep), Some(checkout.clone()), "{bin}");
        }
    }

    /// A checkout with neither a package.json nor a node_modules at its top, whose launcher starts a Pi deeper in
    /// it. Returns the checkout and the launcher.
    fn vendored(home: &Path) -> (PathBuf, PathBuf) {
        let checkout = home.join("src/my-pi");
        let launcher = checkout.join("bin/my-pi");
        write(&launcher, "#!/usr/bin/env node\n");
        let vendor = checkout.join("vendor/pi");
        write(&vendor.join("package.json"), r#"{"name": "pi-monorepo"}"#);
        write(
            &vendor.join("node_modules/jiti/package.json"),
            r#"{"name": "jiti"}"#,
        );
        let pi = vendor.join("packages/coding-agent");
        write(
            &pi.join("package.json"),
            r#"{"name": "@earendil-works/pi-coding-agent", "bin": {"pi": "dist/bundle/cli.js"}}"#,
        );
        write(&pi.join("dist/bundle/cli.js"), "#!/usr/bin/env node\n");
        (checkout, launcher)
    }

    #[test]
    fn a_checkout_with_its_pi_deeper_inside_is_shown_whole() {
        let dir = testdir::TestDir::new("pi", "vendored");
        let home = std::fs::canonicalize(dir.path()).unwrap();
        let (checkout, launcher) = vendored(&home);
        assert_eq!(package_of(&launcher), Some(checkout));
    }

    #[test]
    fn a_package_json_above_such_a_checkout_changes_nothing() {
        let dir = testdir::TestDir::new("pi", "vendored-home");
        let home = std::fs::canonicalize(dir.path()).unwrap();
        let (checkout, launcher) = vendored(&home);
        for json in [
            r#"{"dependencies": {"x": "1"}}"#,
            r#"{"name": "me", "bin": {"other": "bin/other"}}"#,
        ] {
            write(&home.join("package.json"), json);
            assert_eq!(package_of(&launcher), Some(checkout.clone()), "{json}");
        }
        write(
            &home.join("node_modules/x/package.json"),
            r#"{"name": "x"}"#,
        );
        assert_eq!(package_of(&launcher), Some(checkout));
    }

    /// A launcher on Bun in a checkout of its own, the adapter from npm, and Bun in a folder of the home folder.
    fn laid_out(base: &Path) -> (PathBuf, PathBuf, PathBuf) {
        let launcher = base.join("home/src/launcher/bin/pi-launch");
        write(&launcher, "#!/usr/bin/env bun\nconsole.log('pi');\n");
        std::fs::create_dir_all(base.join("home/src/launcher/node_modules")).unwrap();
        let adapter = base.join("home/npm/lib/node_modules/pi-acp/dist/index.js");
        write(&adapter, "#!/usr/bin/env node\n");
        std::fs::create_dir_all(base.join("home/npm/lib/node_modules/pi-acp/node_modules"))
            .unwrap();
        let bun = base.join("home/.bun/bin/bun");
        write(&bun, "\x7fELF");
        (launcher, adapter, bun)
    }

    #[test]
    fn an_install_shows_its_two_packages_and_its_runtime() {
        let dir = testdir::TestDir::new("pi", "find");
        let base = dir.path().to_path_buf();
        let (launcher, adapter, bun) = laid_out(&base);
        let home = base.join("home");
        let private = vec![home.join(".ssh"), home.join(".pi")];
        let found = find(&launcher, Some(&adapter), &home, &private, &|n| {
            (n == "bun").then(|| bun.clone())
        })
        .unwrap();
        assert_eq!(found.runtime, bun);
        assert!(found.on_bun());
        assert_eq!(
            found.folders,
            vec![
                home.join("src/launcher"),
                home.join("npm/lib/node_modules/pi-acp")
            ]
        );
        assert_eq!(found.args(), vec![adapter.to_string_lossy().into_owned()]);
        let env = found.env(false);
        assert!(env.contains(&("PI_ACP_PI_COMMAND", launcher.to_string_lossy().into_owned())));
        assert!(env.contains(&("BUN_RUNTIME_TRANSPILER_CACHE_PATH", "0".into())));
        // With tools, the launcher is Workroom's, which starts the account's with the extension that has them.
        let launch = format!("{FENCED_TOOLS_DIR}/launch");
        assert!(found
            .env(true)
            .contains(&("PI_ACP_PI_COMMAND", launch.clone())));
        let [(name, script, program), (_, extension, _), (_, servers, _)] = found.tools_files(
            &[serde_json::json!({"name": "echo", "command": "/bin/echo"})],
            FENCED_TOOLS_DIR,
        );
        assert!(program && launch.ends_with(name));
        assert!(script.contains(&format!(
            "exec '{}' \"$@\" -e '{FENCED_TOOLS_DIR}/workroom-tools.mjs'",
            launcher.display()
        )));
        assert!(extension.contains("registerTool"));
        assert_eq!(servers, r#"[{"command":"/bin/echo","name":"echo"}]"#);
        assert!([MESSAGE_BEGINS, MESSAGE_ENDS, MODEL_USED, MARKS]
            .iter()
            .all(|word| extension.contains(&format!("\"{word}\""))
                || extension.contains(&format!("env.{word}"))));
        assert_eq!(found.binds().len(), 3);
        assert_eq!(found.runtime_dir(), home.join(".bun/bin"));
        assert_eq!(found.problem_now(), None);
        // A runtime in a private place is refused when the install is found, and again before a turn.
        let kept_out = vec![home.join(".bun")];
        let said = find(&launcher, Some(&adapter), &home, &kept_out, &|n| {
            (n == "bun").then(|| bun.clone())
        })
        .unwrap_err();
        assert!(said.contains(".bun/bin/bun meets"), "{said}");
        let later = Install {
            private: kept_out,
            ..found.clone()
        };
        let said = later.problem_now().unwrap();
        assert!(said.contains(".bun/bin/bun meets"), "{said}");
        // A key file put in a shown folder since is found before the next turn.
        write(&home.join("src/launcher/node_modules/x/.env"), "KEY=x\n");
        let now = found.problem_now().unwrap();
        assert!(
            now.contains(".env") && now.contains("cannot be shown"),
            "{now}"
        );
    }

    #[test]
    fn only_an_adapter_that_marks_an_extensions_words_is_sent_the_marks() {
        let dir = testdir::TestDir::new("pi", "marks");
        let (launcher, adapter, bun) = laid_out(dir.path());
        let home = dir.path().join("home");
        let found = find(&launcher, Some(&adapter), &home, &[], &|n| {
            (n == "bun").then(|| bun.clone())
        })
        .unwrap();
        let package = home.join("npm/lib/node_modules/pi-acp/package.json");
        for (json, marks) in [
            (r#"{"name": "pi-acp", "version": "0.0.32"}"#, true),
            (r#"{"name": "pi-acp", "version": "0.1.0"}"#, true),
            (r#"{"name": "pi-acp", "version": "1.0.0-beta.1"}"#, true),
            (r#"{"name": "pi-acp", "version": "0.0.31"}"#, false),
            (r#"{"name": "pi-acp"}"#, false),
            (r#"{"name": "another", "version": "9.0.0"}"#, false),
        ] {
            write(&package, json);
            let [(_, script, _), ..] = found.tools_files(&[], FENCED_TOOLS_DIR);
            assert_eq!(
                script.contains(&format!("export {MARKS}=1\n")),
                marks,
                "{json}"
            );
        }
    }

    #[test]
    fn the_tools_know_workrooms_program_by_its_path() {
        let line = format!("const AT_WORKROOM = \"{}\";", crate::mcp::WORKROOM_BRIDGE);
        assert!(EXTENSION.contains(&line));
    }

    #[test]
    fn a_script_where_the_sandbox_hides_programs_is_shown_by_its_one_file() {
        let local = |f: &str| PathBuf::from("/usr/local").join(f);
        let mut got = Install {
            launcher: local("bin/my-pi"),
            adapter: local("lib/node_modules/pi-acp/dist/index.js"),
            runtime: local("bin/bun"),
            folders: vec![local("")],
            home: PathBuf::from("/people/me"),
            private: vec![],
        };
        // The folder of the system's is shown already, and shown again it would bring back what is hidden there.
        let shown = |got: &Install| {
            got.binds()
                .into_iter()
                .map(|(_, at)| at)
                .collect::<Vec<_>>()
        };
        assert_eq!(shown(&got), ["/usr/local/bin/bun", "/usr/local/bin/my-pi"]);
        got.adapter = local("bin/pi-acp");
        got.folders.push(local("lib/node_modules/x"));
        assert_eq!(
            shown(&got),
            [
                "/usr/local/lib/node_modules/x",
                "/usr/local/bin/bun",
                "/usr/local/bin/my-pi",
                "/usr/local/bin/pi-acp"
            ]
        );
        // The runtime by the name it is found by, where this machine has it by a link there.
        for name in RUNTIMES {
            let at = local("bin").join(name);
            let Some(real) = std::fs::canonicalize(&at).ok().filter(|r| *r != at) else {
                continue;
            };
            let linked = Install {
                runtime: real,
                ..got.clone()
            };
            assert!(shown(&linked).contains(&at.to_string_lossy().into_owned()));
        }
        assert_eq!(got.file_problem(), None);
        got.private = vec![got.adapter.clone()];
        assert!(got.file_problem().unwrap().contains("bin/pi-acp meets"));
    }

    #[test]
    fn an_install_that_would_show_keys_or_private_folders_is_refused() {
        let dir = testdir::TestDir::new("pi", "refuse");
        let base = dir.path().to_path_buf();
        let (launcher, adapter, bun) = laid_out(&base);
        let home = base.join("home");
        let bun_of = |n: &str| (n == "bun").then(|| bun.clone());
        // No adapter: what to install is said.
        let said = find(&launcher, None, &home, &[], &bun_of).unwrap_err();
        assert!(said.contains("npm install -g pi-acp"), "{said}");
        // No runtime on PATH.
        let said = find(&launcher, Some(&adapter), &home, &[], &|_| None).unwrap_err();
        assert!(
            said.contains("`bun`") && said.contains("not found"),
            "{said}"
        );
        // An auth.json in the launcher's checkout.
        write(&home.join("src/launcher/auth.json"), "{}\n");
        let said = find(&launcher, Some(&adapter), &home, &[], &bun_of).unwrap_err();
        assert!(said.contains("auth.json"), "{said}");
        std::fs::remove_file(home.join("src/launcher/auth.json")).unwrap();
        // A launcher kept in a private folder (Pi's own ~/.pi, say).
        let said = find(
            &launcher,
            Some(&adapter),
            &home,
            &[home.join("src")],
            &bun_of,
        )
        .unwrap_err();
        assert!(said.contains("shown nothing of"), "{said}");
        // A launcher straight in the home folder would show all of it.
        let loose = home.join("bin/pi");
        write(&loose, "#!/usr/bin/env node\n");
        let said = find(&loose, Some(&adapter), &home, &[], &|n| {
            (n == "node").then(|| bun.clone())
        })
        .unwrap_err();
        assert!(said.contains("whole home folder"), "{said}");
        // A launcher that is no node or bun script.
        write(&launcher, "#!/bin/sh\nexec pi \"$@\"\n");
        let said = find(&launcher, Some(&adapter), &home, &[], &bun_of).unwrap_err();
        assert!(said.contains("run by node or bun"), "{said}");
    }

    #[test]
    fn pi_is_told_the_accounts_server_and_model_as_the_sandbox_reaches_it() {
        let s = server(Some(65536));
        let list: serde_json::Value =
            serde_json::from_str(&models_json(&s, "http://127.0.0.1:8080")).unwrap();
        let p = &list["providers"][PROVIDER];
        assert_eq!(p["baseUrl"], "http://127.0.0.1:8080/v1");
        assert_eq!(p["api"], "openai-completions");
        assert_eq!(p["apiKey"], crate::server::PLACEHOLDER_TOKEN);
        assert_eq!(p["models"][0]["id"], "qwen-4");
        assert_eq!(p["models"][0]["contextWindow"], 65536);
        let settings: serde_json::Value = serde_json::from_str(&settings_json(&s)).unwrap();
        assert_eq!(settings["defaultProvider"], PROVIDER);
        assert_eq!(settings["defaultModel"], "qwen-4");
        assert_eq!(settings["quietStartup"], true);
        let env = server_env(&s, "http://127.0.0.1:8080");
        assert!(env.contains(&("PI_LOCAL_BASE_URL", "http://127.0.0.1:8080/v1".into())));
        assert!(env.contains(&("PI_LOCAL_MODEL", "qwen-4".into())));
        assert!(env.contains(&("PI_LOCAL_CTX", "65536".into())));
        assert!(env.contains(&("PI_LOCAL_MAX_TOKENS", "16384".into())));
        // A large model's reply is no longer than Pi's own; a small one's leaves room for the conversation.
        for (size, reply) in [(1_000_000, "16384"), (32_768, "8192"), (1024, "256")] {
            let env = server_env(&server(Some(size)), "http://127.0.0.1:8080");
            assert!(env.contains(&("PI_LOCAL_MAX_TOKENS", reply.into())));
        }
        // Without a size the program finds its own: none is made up.
        let s = server(None);
        assert!(!models_json(&s, "http://127.0.0.1:8080").contains("contextWindow"));
        assert!(!server_env(&s, "http://127.0.0.1:8080")
            .iter()
            .any(|(n, _)| ["PI_LOCAL_CTX", "PI_LOCAL_MAX_TOKENS"].contains(n)));
    }
}
