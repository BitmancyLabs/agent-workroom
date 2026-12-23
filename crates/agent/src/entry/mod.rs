//! The agent program as it is started: which program it is, the program itself, its sign-in file, its places on the
//! network, and the tool folders the person lets it use. Each is shown read-only in the sandbox. The sign-in file is
//! never opened here.

use std::path::{Path, PathBuf};

use crate::kinds::{AgentKind, Protocol};

// The parts of the module, whose items are named as the module's own.
mod places;
pub use places::*;

/// Where the agent program is shown inside the fence. Not under `/usr/local/bin`: that folder is read-only there.
pub const FENCED_AGENT_DIR: &str = "/opt/workroom/agent";
/// The folder the host's sign-in file is shown in inside the fence, read-only.
pub const FENCED_LOGIN_DIR: &str = "/run/workroom-login";
/// Where the host's sign-in file is shown inside the fence, read-only. The login folder holds a link to it.
pub const FENCED_LOGIN_FILE: &str = "/run/workroom-login/credentials.json";
/// The sign-in file's name in the folder that is shown at [`FENCED_LOGIN_DIR`].
pub const SHOWN_LOGIN_NAME: &str = "credentials.json";
/// The name Claude Code looks for in its own settings folder.
pub const LOGIN_LINK_NAME: &str = ".credentials.json";
/// Where the person's tool folders are shown inside the fence: `/opt/workroom/tools/1` and so on. Not at their own path:
/// the agent program closes people's home folders to its commands, and that is where such tools are installed.
const FENCED_TOOLS_DIR: &str = "/opt/workroom/tools";
/// Where a link made in a work copy may point and still come back to the project (`fence::copy::Limits::link_roots`):
/// the system's programs, and the tool folders, each shown read-only at the same place in every sandbox. A Python
/// `.venv` names its interpreter in one of them.
pub const LINK_ROOTS: &[&str] = &["/usr", FENCED_TOOLS_DIR];
/// The folder Claude Code's list of MCP servers is shown in inside the fence, read-only, and the list's file there
/// (`mcp::claude_config`). The folder is one of Workroom's data folder, written before the sandbox is made.
pub const FENCED_MCP_DIR: &str = "/opt/workroom/mcp";
pub const FENCED_MCP_CONFIG: &str = "/opt/workroom/mcp/servers.json";
/// Where the program of an MCP server is shown inside the fence, read-only, when it lies neither in `/usr` nor in a
/// tool folder: `/opt/workroom/mcp-programs/ID/NAME`. The file alone is shown, not its folder.
const FENCED_MCP_PROGRAMS: &str = "/opt/workroom/mcp-programs";
/// Where Debian and its kin keep the links behind `awk`, `cc`, `which` and others: `/usr/bin/cc` leads here, and from
/// here back into `/usr`. Without it those commands are not found in the fence. It holds links only.
pub const SYSTEM_LINKS: &str = "/etc/alternatives";
/// Where systems keep the certificate authorities that programs trust, and OpenSSL's settings file. Claude Code
/// carries its own list; other agent programs (a Go program such as Antigravity CLI, a program built on the system's
/// OpenSSL such as Copilot CLI) read the system's, and without it cannot check any server, even to renew their
/// sign-in. Public data only: `/etc/ssl/private` is never among them.
pub const SYSTEM_CERTS: [&str; 4] = [
    "/etc/ssl/certs",
    "/etc/ssl/openssl.cnf",
    "/etc/pki/tls/certs",
    "/etc/pki/ca-trust/extracted",
];
/// The programs' places inside the fence when there are no tool folders (the fence sets the same).
pub const FENCED_PATH: &str = "/usr/local/bin:/usr/bin:/bin";
/// The one folder of `/usr` the fence does not show: it puts an empty folder of its own there (`fence::bwrap`). A
/// program of this machine's `/usr/local/bin` is not found in the fence by that path.
pub(crate) const UNSHOWN_SYSTEM_DIR: &str = "/usr/local/bin";
/// Folders of a home folder that hold keys or sign-ins of well-known programs. None is shown to an agent as tools.
const PRIVATE_FOLDERS: [&str; 21] = [
    ".aws",
    ".azure",
    ".cargo",
    ".claude",
    ".codex",
    ".config",
    ".copilot",
    ".docker",
    ".gem",
    ".gemini",
    ".gnupg",
    ".gradle",
    ".hermes",
    ".kube",
    ".local/share/keyrings",
    ".m2",
    ".mozilla",
    ".password-store",
    ".pi",
    ".ssh",
    ".terraform.d",
];
/// Folders of downloaded packages inside the private folders above, which hold no keys and which builds read: an
/// `agent.extra_ro` bind may show one (`~/.cargo/registry`), never the private folder around it.
const PACKAGE_CACHES: [&str; 4] = [
    ".cargo/registry",
    ".cargo/git",
    ".gradle/caches",
    ".m2/repository",
];
/// Programs that the fence's way to the network and the agent's command sandbox find by name. A tool folder comes
/// first on PATH, so one with its own copy of any of these would stand in for the system's.
const NEEDED_FROM_THE_SYSTEM: [&str; 5] = ["bash", "bwrap", "sh", "sleep", "socat"];

/// A sign-in shown to an agent other than Claude Code only until its conversation is open.
///
/// Such a program has no wall of its own around its sign-in (`wall.rs` is Claude Code's), so Workroom takes the file
/// away instead. The sandbox shows a folder of Workroom's at [`FENCED_LOGIN_DIR`]. Before each turn the person's
/// sign-in file is given a second name in that folder (a hard link: the file is not opened, read or copied), and as
/// soon as the program has opened its conversation, before the prompt is sent, that name is removed again. The program
/// has read its sign-in by then; no tool call can come before the prompt, so none of the agent's tools or commands
/// finds the file in the sandbox.
///
/// Claude Code is shown its sign-in the same way, but for the whole turn, behind its wall (`wall.rs`). Because a folder
/// is shown and not the file itself, a sign-in that another of the person's Claude sessions renews while the turn runs
/// (a new file in the old one's place) is shown in its place at once ([`SignInShown::refresh`]): the program finds the
/// new one when its old one stops working, instead of losing the turn.
///
/// A hard link needs the sign-in file and the folder on one file system. Where they are not, [`SignInShown::try_new`]
/// says no, and the file is shown for the whole turn as before.
#[derive(Debug, Clone)]
pub struct SignInShown {
    /// The person's sign-in file, by its real path.
    file: PathBuf,
    /// Workroom's folder, shown read-only at [`FENCED_LOGIN_DIR`].
    dir: PathBuf,
}

impl SignInShown {
    /// The folder `dir` (made already, private) can hold a second name of `file`. Tried once, and the name is taken
    /// away again at once. Links are followed first: a link in the folder would lead outside the sandbox.
    pub fn try_new(file: &Path, dir: &Path) -> Result<SignInShown, String> {
        let file = file
            .canonicalize()
            .map_err(|e| format!("the sign-in file cannot be found: {e}"))?;
        if !std::fs::symlink_metadata(&file).is_ok_and(|m| m.is_file()) {
            return Err("the sign-in is not a plain file".into());
        }
        let shown = SignInShown {
            file,
            dir: dir.to_path_buf(),
        };
        shown.show()?;
        shown.take_out()?;
        Ok(shown)
    }

    /// The folder to bind read-only at [`FENCED_LOGIN_DIR`].
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn name(&self) -> PathBuf {
        self.dir.join(SHOWN_LOGIN_NAME)
    }

    /// Before a turn: the sign-in is shown in the folder, under a fresh second name (the program may have replaced
    /// the file since the last turn).
    pub fn show(&self) -> Result<(), String> {
        self.take_out()?;
        std::fs::hard_link(&self.file, self.name()).map_err(|e| {
            format!(
                "the sign-in file cannot be shown to the agent from Workroom's data folder: {e}"
            )
        })
    }

    /// Once the conversation is open, and at the end of every turn: the second name is removed. Nothing there is
    /// fine.
    pub fn take_out(&self) -> Result<(), String> {
        match std::fs::remove_file(self.name()) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!(
                "the sign-in file's second name cannot be removed from Workroom's data folder: {e}"
            )),
        }
    }

    /// While a turn runs: when the person's sign-in file is another file than the one shown (a program of theirs
    /// renewed the sign-in and wrote a new file in its place), the new one is shown instead, in one step: a second
    /// name is made beside it and renamed over the shown one, so the program never finds the name missing. The file
    /// is not opened. Returns whether it was shown anew.
    pub fn refresh(&self) -> Result<bool, String> {
        use std::os::unix::fs::MetadataExt;
        let now = std::fs::symlink_metadata(&self.file)
            .map_err(|e| format!("the sign-in file cannot be found: {e}"))?;
        if !now.is_file() {
            return Err("the sign-in is not a plain file any more".into());
        }
        if let Ok(shown) = std::fs::symlink_metadata(self.name()) {
            if shown.dev() == now.dev() && shown.ino() == now.ino() {
                return Ok(false);
            }
        }
        let next = self.dir.join(format!("{SHOWN_LOGIN_NAME}.next"));
        let _ = std::fs::remove_file(&next);
        std::fs::hard_link(&self.file, &next)
            .and_then(|()| std::fs::rename(&next, self.name()))
            .map_err(|e| {
                let _ = std::fs::remove_file(&next);
                format!("the renewed sign-in cannot be shown to the agent: {e}")
            })?;
        Ok(true)
    }

    /// Is the sign-in shown in the folder now?
    pub fn is_shown(&self) -> bool {
        std::fs::symlink_metadata(self.name()).is_ok()
    }
}

/// The agent program as Workroom starts it: Claude Code in its headless stream mode, or another program in its ACP
/// mode (`kinds.rs`).
#[derive(Debug, Clone)]
pub struct AgentEntry {
    pub id: String,
    /// Which program this is, and so how it is spoken to.
    pub kind: AgentKind,
    /// The words after the program that start it in its ACP mode. Empty for Claude Code.
    pub args: Vec<String>,
    /// The program on the host, by its real path. It is bound read-only into the fence.
    pub program: PathBuf,
    /// The program as it was named: the path given, or where it was found on PATH, with links not resolved. A
    /// program that updates itself (claude's own install) keeps this path while its real path changes, so
    /// "Before you start" names this one.
    pub program_named: PathBuf,
    /// The agent's own sign-in file on the host, bound read-only into the fence. This program never opens it.
    pub login_file: Option<PathBuf>,
    /// The only places the fenced agent may reach on the network, each `host:port`. Empty: no network at all.
    pub egress: Vec<(String, u16)>,
    /// The places the person opened to commands and tool programs too (`agent.commands_egress`), as the settings say
    /// it, whatever this entry runs as. What such a program reaches is [`AgentEntry::open_places`].
    pub commands_egress: Vec<(String, u16)>,
    /// More read-only binds (source, destination), for a stand-in agent's helpers.
    pub extra_ro: Vec<(String, String)>,
    /// Folders with tools (node, a Rust toolchain) that the person lets every agent use, by their real paths.
    pub tools: Vec<PathBuf>,
    /// The person's home folder, for the rules on tool folders.
    pub user_home: Option<PathBuf>,
    /// The person's standing rules on what an agent may do without asking.
    pub rules: crate::rules::Rules,
    /// The login folder and sign-in file of every account of the settings (`accounts.rs`), whichever account this
    /// entry runs as. The rules that keep [`AgentEntry::login_file`] out of what an agent is shown hold for each of
    /// them: an agent that runs as one account is shown nothing of another's sign-in.
    pub kept: Vec<PathBuf>,
    /// The person's own model server, when this entry runs as a local-model account (`server.rs`). Then
    /// [`AgentEntry::login_file`] is none and [`AgentEntry::egress`] is that server's own list: the server when it
    /// speaks HTTPS, nothing when it speaks plain HTTP and is reached through the bridge.
    pub server: Option<crate::server::ModelServer>,
    /// The MCP servers this entry's agent is given (`mcp.rs`): those its task's named agent names, each as the
    /// fence shows it. Empty for every entry of the settings themselves; [`AgentEntry::with_mcp`] fills it for one
    /// task.
    pub mcp: Vec<crate::mcp::McpUse>,
    /// Hermes Agent's install, for an entry of that kind (`hermes.rs`): the Python that is started in place of the
    /// launcher found on PATH, and the folders shown for it.
    pub hermes: Option<crate::hermes::Install>,
    /// Pi's install, for an entry of that kind (`pi.rs`): the runtime that is started with the pi-acp adapter in
    /// place of the launcher found on PATH, and the folders shown for them.
    pub pi: Option<crate::pi::Install>,
}

/// What an agent is told of the network ([`AgentEntry::told_network`]), each place `host:port`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToldNetwork {
    /// Every place it reaches.
    pub reaches: Vec<String>,
    /// Those of them that only the agent program itself reaches.
    pub alone: Vec<String>,
    /// Those that its commands and tool programs reach too.
    pub opened: Vec<String>,
    /// Its commands reach none at all, whatever is opened: Claude Code's own command sandbox has no network.
    pub commands_closed: bool,
}

impl AgentEntry {
    /// This entry as the agent of a task that uses these MCP servers. A remote server's place is added to the
    /// network list, of this entry alone, when the agent is Claude Code, which is always given remote servers. An
    /// ACP agent is given them only when it says at `initialize` that it takes them, after its sandbox is made, so
    /// for it the place is held back ([`AgentEntry::held_places`]) and opened on the session's proxy only then. A
    /// program is looked for on this machine: an absolute path by where it
    /// leads, a bare name in the tool folders and then in the system's places, as the fence's PATH would find it.
    /// One that is not there, is no file, or lies where private files are ([`mcp_program_place`]) is refused, and
    /// so is the whole entry: a task is not started with fewer tools than its agent names.
    pub fn with_mcp(
        mut self,
        servers: &[crate::mcp::McpServer],
        data: &Path,
    ) -> Result<AgentEntry, String> {
        use crate::mcp::{McpUse, Transport};
        self.mcp.clear();
        for server in servers {
            let at = |why: String| format!("the tool {} ([mcp.{}]): {why}", server.id, server.id);
            let (command, bind) = match &server.transport {
                Transport::Http { host, port, .. } => {
                    if self.protocol() == Protocol::ClaudeStream
                        && !self.egress.iter().any(|(h, p)| h == host && p == port)
                    {
                        self.egress.push((host.clone(), *port));
                    }
                    (String::new(), None)
                }
                Transport::Stdio { command, .. } if command.starts_with('/') => {
                    mcp_program_place(
                        command,
                        self.user_home.as_deref(),
                        data,
                        self.login_file.as_deref(),
                        &self.kept,
                    )
                    .map_err(at)?;
                    let real = std::fs::canonicalize(command)
                        .ok()
                        .filter(|p| p.is_file() && p.to_str().is_some())
                        .ok_or_else(|| {
                            at(format!(
                                "its program {command} is not a file on this machine"
                            ))
                        })?;
                    if let Some(runner) = unseen_runner(&real, &self.tools) {
                        return Err(at(script_problem(command, &runner)));
                    }
                    let in_tools = self.tool_binds().into_iter().find_map(|(src, dst)| {
                        real.strip_prefix(&src)
                            .ok()
                            .map(|rest| format!("{dst}/{}", rest.to_string_lossy()))
                    });
                    if real.starts_with("/usr") && !real.starts_with(UNSHOWN_SYSTEM_DIR) {
                        (real.to_string_lossy().into_owned(), None)
                    } else if let Some(shown) = in_tools {
                        (shown, None)
                    } else {
                        let name = real
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "server".into());
                        let shown = format!("{FENCED_MCP_PROGRAMS}/{}/{name}", server.id);
                        (
                            shown.clone(),
                            Some((real.to_string_lossy().into_owned(), shown)),
                        )
                    }
                }
                Transport::Stdio { command, .. } => {
                    // As the fence's PATH would find it: each tool folder's programs, then the system's places. A
                    // place's file counts only when the fence finds it there too: a link in /usr/local/bin into a
                    // home folder is there on this machine and not in the sandbox.
                    let places = fenced_places(&self.tools);
                    let found = places
                        .iter()
                        .map(|dir| format!("{dir}/{command}"))
                        .find(|shown| fence_finds(Path::new(shown), &self.tools));
                    let Some(found) = found else {
                        let local = Path::new(UNSHOWN_SYSTEM_DIR).join(command);
                        if local.is_file() {
                            return Err(at(format!(
                                "its program {command} is {}, and the sandbox does not show {UNSHOWN_SYSTEM_DIR} (it \
                                 puts a folder of its own there); name the program by its own path in command, \
                                 and it is shown by its one file, or put its folder in agent.tools",
                                local.display()
                            )));
                        }
                        let here = places
                            .iter()
                            .filter_map(|dir| host_of(&Path::new(dir).join(command), &self.tools))
                            .find(|host| host.is_file());
                        return Err(at(match here {
                            Some(host) => format!(
                                "its program {command} is {}, which leads where the sandbox does not show it (a \
                                 link into a home folder?); name the program by its own path in command, or put \
                                 its folder in agent.tools",
                                host.display()
                            ),
                            None => format!(
                                "no program {command} was found in the agent's tool folders or in {FENCED_PATH}"
                            ),
                        }));
                    };
                    let host = host_of(Path::new(&found), &self.tools)
                        .ok_or_else(|| at(format!("its program {command} cannot be found")))?;
                    if let Some(runner) = unseen_runner(&host, &self.tools) {
                        return Err(at(script_problem(command, &runner)));
                    }
                    (found, None)
                }
            };
            self.mcp.push(McpUse {
                server: server.clone(),
                command,
                bind,
            });
        }
        Ok(self)
    }

    /// The places of this entry's remote tools that are not on its network list: an ACP agent's, which its session's
    /// proxy refuses until the program has said that it takes remote servers. Each once.
    pub fn held_places(&self) -> Vec<(String, u16)> {
        let mut out: Vec<(String, u16)> = Vec::new();
        for place in self.mcp.iter().filter_map(|m| m.server.place()) {
            if !self.egress.contains(&place) && !out.contains(&place) {
                out.push(place);
            }
        }
        out
    }

    /// The read-only binds of the MCP servers' programs that the fence does not show already (source, destination).
    pub fn mcp_binds(&self) -> Vec<(String, String)> {
        self.mcp.iter().filter_map(|m| m.bind.clone()).collect()
    }

    /// This entry as a local-model account's: pointed at the person's server, with no sign-in file and no place on
    /// the network but that server, whatever the settings of its kind say.
    pub fn with_server(mut self, server: crate::server::ModelServer) -> AgentEntry {
        self.login_file = None;
        self.egress = server.tunnels();
        self.server = Some(server);
        self
    }

    /// The places any program of the sandbox may have a tunnel to, commands and tool programs included; every other
    /// place of [`AgentEntry::tunnel_places`] is for the agent program itself alone (`proxy::Proxy::start_checked`).
    /// On a model server of the person's own that server, and nothing else: no sign-in of anybody's is used there,
    /// and it is the one place such an account reaches. Else what the person opened (`agent.commands_egress`).
    pub fn open_places(&self) -> Vec<(String, u16)> {
        match &self.server {
            Some(server) => server.tunnels(),
            None => self.commands_egress.clone(),
        }
    }

    /// Every place the session's proxy gives a tunnel to: the network list, and what is open to commands beside it.
    pub fn tunnel_places(&self) -> Vec<(String, u16)> {
        let mut out = self.egress.clone();
        for place in self.open_places() {
            if !out.contains(&place) {
                out.push(place);
            }
        }
        out
    }

    /// Every place a command or a tool program can reach, each `host:port`. Claude Code's commands reach none of
    /// them: its own command sandbox takes the network from them (`wall::settings`).
    pub fn commands_reach(&self) -> Vec<String> {
        self.with_server_place(&self.open_places())
    }

    /// Every place a fenced program of this entry can reach, each `host:port`: its network list, what is open to
    /// commands beside it, and its model server.
    pub fn reaches(&self) -> Vec<String> {
        self.with_server_place(&self.tunnel_places())
    }

    fn with_server_place(&self, places: &[(String, u16)]) -> Vec<String> {
        let mut out: Vec<String> = places.iter().map(|(h, p)| format!("{h}:{p}")).collect();
        if let Some(place) = self.server.as_ref().map(|s| s.place()) {
            if !out.contains(&place) {
                out.push(place);
            }
        }
        out
    }

    /// What the agent is told it can reach: [`AgentEntry::reaches`] without a model server behind the bridge. The
    /// sandbox reaches that one only through its own end of the bridge, where the agent program is pointed already;
    /// at the server's own address nothing answers in there, and an agent told of it tried it and told the person
    /// that its model server was down.
    pub fn told_reaches(&self) -> Vec<String> {
        let mut out = self.reaches();
        if let Some(server) = self.server.as_ref().filter(|s| s.bridged()) {
            let (place, listed) = (server.place(), self.egress.iter());
            if !listed.map(|(h, p)| format!("{h}:{p}")).any(|l| l == place) {
                out.retain(|p| *p != place);
            }
        }
        out
    }

    /// All the agent is told of the network: what it reaches, and which of that its commands and tools do.
    pub fn told_network(&self) -> ToldNetwork {
        let (reaches, open) = (self.told_reaches(), self.commands_reach());
        let (opened, alone) = reaches.iter().cloned().partition(|p| open.contains(p));
        ToldNetwork {
            reaches,
            alone,
            opened,
            commands_closed: self.protocol() == Protocol::ClaudeStream,
        }
    }

    pub fn protocol(&self) -> Protocol {
        self.kind.protocol()
    }

    /// Where the link to the sign-in file goes in the agent's own folder (the session's login folder), when the
    /// program keeps its sign-in in one file. Claude Code is given that folder as `CLAUDE_CONFIG_DIR`; every other
    /// program is given it as its home folder, so the link goes where the program looks under its home.
    pub fn login_link(&self) -> Option<&'static str> {
        match self.kind {
            AgentKind::Claude => Some(LOGIN_LINK_NAME),
            other => other.sign_in(),
        }
    }

    /// May this folder be shown to the agent read-only, as an `agent.extra_ro` bind may? The same rules: not a
    /// sign-in, not a private folder of the home folder, not this program's data folder. A folder the person shares
    /// with one task or project (Workroom's shares) is asked this when it is shared and before each turn.
    pub fn check_bind(&self, src: &str, data: &Path) -> Result<(), String> {
        bind_place(
            src,
            self.user_home.as_deref(),
            data,
            self.login_file.as_deref(),
            &self.kept,
        )
    }

    /// The rules on tool folders once more, before a turn: each folder is bound by its path every time the program
    /// starts, and may have gone or changed since this program was started. So may Hermes' install folders, which
    /// are looked through again for files that hold keys ([`crate::hermes::Install::problem_now`]).
    pub fn check_tools(&self, data: &Path) -> Result<(), String> {
        if let Some(why) = self.hermes.as_ref().and_then(|h| h.problem_now()) {
            return Err(why);
        }
        if let Some(why) = self.pi.as_ref().and_then(|p| p.problem_now()) {
            return Err(why);
        }
        for (src, _) in &self.extra_ro {
            bind_place(
                src,
                self.user_home.as_deref(),
                data,
                self.login_file.as_deref(),
                &self.kept,
            )
            .map_err(|e| {
                format!("{e}. Put the folder right, or start the program again with other binds.")
            })?;
        }
        for dir in &self.tools {
            let now = tool_folder(
                &dir.to_string_lossy(),
                self.user_home.as_deref(),
                data,
                self.login_file.as_deref(),
                &self.kept,
            )
            .and_then(|now| {
                if now == *dir {
                    Ok(())
                } else {
                    Err(format!(
                        "WORKROOM_AGENT_TOOLS: {} leads to {} since the program was started",
                        dir.display(),
                        now.display()
                    ))
                }
            });
            now.map_err(|e| {
                format!(
                    "{e}. Put the folder right, or start the program again with another WORKROOM_AGENT_TOOLS."
                )
            })?;
        }
        Ok(())
    }

    /// The program this machine starts for the agent: Hermes' Python for Hermes Agent, the runtime of Pi's launcher
    /// for Pi, else the program itself.
    pub fn run_program(&self) -> &Path {
        if let Some(p) = &self.pi {
            return &p.runtime;
        }
        match &self.hermes {
            Some(h) => &h.python,
            None => &self.program,
        }
    }

    /// The read-only binds that show the program in the fence (source, destination): the program file at
    /// [`AgentEntry::fenced_program`], or Hermes' install folders at their own paths.
    pub fn program_binds(&self) -> Vec<(String, String)> {
        if let Some(p) = &self.pi {
            return p.binds();
        }
        match &self.hermes {
            Some(h) => h.binds(),
            None => vec![(
                self.program.to_string_lossy().into_owned(),
                self.fenced_program(),
            )],
        }
    }

    /// The path of the program inside the fence.
    pub fn fenced_program(&self) -> String {
        if let Some(h) = &self.hermes {
            // A Python environment works only from where it was made, so it is shown at its own path.
            return h.python.to_string_lossy().into_owned();
        }
        if let Some(p) = &self.pi {
            // The runtime is shown at its own path, where the launcher's `#!/usr/bin/env` finds it on PATH.
            return p.runtime.to_string_lossy().into_owned();
        }
        let name = self
            .program
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "agent".into());
        // A version number as a file name (claude's own install names the file so) reads badly in a process list.
        let name = if name.chars().all(|c| c.is_ascii_digit() || c == '.') {
            self.id.clone()
        } else {
            name
        };
        format!("{FENCED_AGENT_DIR}/{name}")
    }

    /// The read-only binds of the tool folders (source, destination).
    pub fn tool_binds(&self) -> Vec<(String, String)> {
        self.tools
            .iter()
            .enumerate()
            .map(|(i, dir)| {
                (
                    dir.to_string_lossy().into_owned(),
                    format!("{FENCED_TOOLS_DIR}/{}", i + 1),
                )
            })
            .collect()
    }

    /// Why the program cannot run in the fence, when it can be told: a script whose interpreter the fence does not
    /// show (an npm install's `#!/usr/bin/env node` launcher, with node in a home folder). The fence shows the program
    /// file alone, the system's /usr and the tool folders.
    pub fn program_problem(&self) -> Option<String> {
        if self.hermes.is_some() || self.pi.is_some() {
            // Its Python, or its runtime, and the folders it needs are shown with it (`hermes.rs`, `pi.rs`).
            return None;
        }
        let runner = unseen_runner(&self.program, &self.tools)?;
        let hint = if self.kind == AgentKind::Copilot {
            " An npm install of Copilot CLI keeps it at node_modules/@github/copilot-linux-ARCH/copilot."
        } else {
            ""
        };
        Some(format!(
            "the agent program {} is a script run by `{runner}`, which the sandbox does not show (it shows the \
             system's /usr and your tool folders). Set agent.program to the program's own executable.{hint}",
            self.program.display()
        ))
    }

    /// PATH inside the fence: each tool folder's `bin` (or the folder itself when it has none), then the system's.
    /// None when there are no tool folders.
    pub fn fenced_path(&self) -> Option<String> {
        // Pi's runtime comes first: the launcher names it with `#!/usr/bin/env`.
        let runtime = self
            .pi
            .as_ref()
            .map(|p| format!("{}:", p.runtime_dir().to_string_lossy()));
        if self.tools.is_empty() {
            return runtime.map(|r| r + FENCED_PATH);
        }
        let mut path = runtime.unwrap_or_default();
        for (src, dst) in self.tool_binds() {
            path.push_str(&dst);
            if programs_of(Path::new(&src)) != Path::new(&src) {
                path.push_str("/bin");
            }
            path.push(':');
        }
        Some(path + FENCED_PATH)
    }
}

/// The read-only binds of the system's certificate places that are there (source, destination: the same).
pub fn cert_binds() -> Vec<(String, String)> {
    SYSTEM_CERTS
        .iter()
        .filter(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() || m.is_file()))
        .map(|p| (p.to_string(), p.to_string()))
        .collect()
}

/// Copilot CLI installed with npm: the program on PATH is `npm-loader.js`, a node script that starts the real,
/// native program from the package for this machine. That program, unmodified, is run instead, so the sandbox needs
/// no node. None when `program` is not that launcher or the native program is not there.
pub fn copilot_native(program: &Path) -> Option<PathBuf> {
    if program.file_name()? != "npm-loader.js" {
        return None;
    }
    let package = program.parent()?;
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };
    // Node looks in the package's own node_modules first, then beside the package.
    let places = [
        package.join("node_modules/@github"),
        package.parent()?.to_path_buf(),
    ];
    ["linux", "linuxmusl"]
        .iter()
        .flat_map(|os| {
            places
                .iter()
                .map(move |d| d.join(format!("copilot-{os}-{arch}")).join("copilot"))
        })
        .find(|p| p.is_file())
        .and_then(|p| std::fs::canonicalize(p).ok())
}

/// The programs a default login may be, in the order they are looked for when `agent.kind` is not set: each is a
/// login a person may already have (a plan of their own) and needs nothing else to run. The rest need a model server
/// or settings of their own, so they are never picked for a person.
pub const LOOKED_FOR: [AgentKind; 3] = [
    AgentKind::Claude,
    AgentKind::Copilot,
    AgentKind::Antigravity,
];

/// How the kind of the default login was settled ([`kind_of`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KindFrom {
    /// `agent.kind` says it.
    Set,
    /// `agent.program` names a program and `agent.kind` does not say its kind: Claude Code, as it always was.
    Named,
    /// Neither is set: the first of [`LOOKED_FOR`] found on PATH, one with its sign-in file there before one without.
    Found,
    /// Neither is set and none of [`LOOKED_FOR`] is on this machine. The default login is then Claude Code's, with no
    /// program: Workroom starts, and says what to install or add before a turn can run.
    NoneFound,
}

/// The kind of the default login, and how it was settled. A person who installed only Copilot CLI, or only
/// Antigravity CLI, runs it with no setting: the default is not Claude Code's unless Claude Code is what is here.
/// `found` says where a program of that name is on PATH ([`find_program`] for Workroom itself).
pub fn kind_of(
    home_dir: Option<&Path>,
    var: &dyn Fn(&str) -> Option<String>,
    found: &dyn Fn(&str) -> Option<PathBuf>,
) -> Result<(AgentKind, KindFrom), String> {
    if var("WORKROOM_AGENT_KIND").is_some_and(|k| !k.trim().is_empty()) {
        return Ok((
            AgentKind::parse(var("WORKROOM_AGENT_KIND").as_deref())?,
            KindFrom::Set,
        ));
    }
    if var("WORKROOM_AGENT_PROGRAM").is_some_and(|p| !p.trim().is_empty()) {
        return Ok((AgentKind::Claude, KindFrom::Named));
    }
    let here: Vec<AgentKind> = LOOKED_FOR
        .into_iter()
        .filter(|k| k.program().and_then(found).is_some())
        .collect();
    let signed_in = |k: &AgentKind| {
        home_dir
            .zip(k.sign_in())
            .is_some_and(|(h, f)| h.join(f).exists())
    };
    Ok(match here.iter().find(|k| signed_in(k)).or(here.first()) {
        Some(k) => (*k, KindFrom::Found),
        None => (AgentKind::Claude, KindFrom::NoneFound),
    })
}

/// [`kind_of`], with programs looked for on PATH. For the settings' checks, which need the kind alone.
pub fn default_kind(
    home_dir: Option<&Path>,
    var: &dyn Fn(&str) -> Option<String>,
) -> Result<AgentKind, String> {
    kind_of(home_dir, var, &find_program).map(|(k, _)| k)
}

/// What is said when no agent program is on this machine and none is set: what to install, or what to add instead.
pub const NO_AGENT_PROGRAM: &str =
    "no agent program is on this machine yet (Workroom looks for Claude Code, GitHub \
     Copilot CLI and Antigravity CLI)";

/// The ways out of [`NO_AGENT_PROGRAM`], each a line for a person: each program's own install steps
/// ([`AgentKind::install_steps`]), then the way with no program at all.
pub fn no_agent_program_fixes() -> Vec<String> {
    let mut out =
        vec!["Install the agent program of a plan you have, then check again:".to_string()];
    for kind in LOOKED_FOR {
        let steps = kind.install_steps();
        out.push(format!("  {}: {}", kind.name(), steps[0]));
        out.extend(steps[1..].iter().map(|s| format!("    {s}")));
    }
    out.push(
        "Or, with no program: add an account on a model server of your own, or with an API key, on the page \
         (setup's step Your accounts, or Accounts)."
            .into(),
    );
    out
}

impl AgentEntry {
    /// Is the program there? Not for the default login of a machine with no agent program ([`KindFrom::NoneFound`]):
    /// nothing is started as it, and a turn that would run as it is refused with [`NO_AGENT_PROGRAM`].
    pub fn program_found(&self) -> bool {
        !self.program.as_os_str().is_empty()
    }
}

/// Where this program is installed. The system names a program whose file was replaced while it ran, as an update does,
/// "PATH (deleted)": PATH is meant.
pub fn this_program() -> std::io::Result<PathBuf> {
    std::env::current_exe().map(|exe| without_deleted(&exe))
}

fn without_deleted(exe: &Path) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    let name = exe.as_os_str().as_bytes();
    let name = name.strip_suffix(b" (deleted)").unwrap_or(name);
    PathBuf::from(std::ffi::OsStr::from_bytes(name))
}

/// The agent entry from the environment, with the defaults of its kind.
///   WORKROOM_AGENT_KIND        claude, antigravity, copilot or acp (default: the first of claude, copilot and agy
///                              found on PATH, one signed in first; claude when none is)
///   WORKROOM_AGENT_PROGRAM     the program (default: the kind's program found on PATH, `claude` for Claude Code)
///   WORKROOM_AGENT_ARGS        the words that start an ACP agent's ACP mode, split at spaces (default: the kind's)
///   WORKROOM_AGENT_LOGIN_FILE  its sign-in file, or `none` (default: the kind's, such as ~/.claude/.credentials.json,
///                              when it is there)
///   WORKROOM_AGENT_EGRESS      host:port,... (default: the kind's, api.anthropic.com:443 for Claude Code; empty: no
///                              network)
///   WORKROOM_AGENT_COMMANDS_EGRESS  host:port,... places commands and tool programs may reach too (default: none)
///   WORKROOM_AGENT_TOOLS      DIR:DIR... folders with tools every agent may use, shown read-only and put on its PATH
///   WORKROOM_AGENT_EXTRA_RO    SRC=DST,... more read-only binds
///
/// `data` is this program's data folder by its real path.
///
/// Each variable is read through `var`: the command line uses it to put the settings file behind the environment. `var`
/// gives `Some("")` for a value that is set and empty. `kept` is the
/// login folder and sign-in file of every account of the settings ([`AgentEntry::kept`]).
pub fn agent_from_lookup(
    home_dir: Option<&Path>,
    data: &Path,
    var: &dyn Fn(&str) -> Option<String>,
    kept: &[PathBuf],
) -> Result<AgentEntry, String> {
    let (kind, from) = kind_of(home_dir, var, &find_program)?;
    let named = var("WORKROOM_AGENT_PROGRAM").filter(|s| !s.is_empty());
    let usual = kind.program();
    let program = match (&named, usual) {
        // No agent program here, and none set: the default login has none until one is installed or another account
        // is what new work runs as. Workroom starts all the same.
        _ if from == KindFrom::NoneFound => PathBuf::new(),
        // Model only runs Workroom's own chat agent, this program (`workroom chat-agent`): no program is named for it.
        _ if kind == AgentKind::Model => this_program()
            .map_err(|e| format!("cannot find Workroom's own program for Model only: {e}"))?,
        (Some(p), _) => find_program(p).ok_or(format!("the agent program {p} was not found"))?,
        (None, Some(name)) => find_program(name).ok_or(format!(
            "no `{name}` program was found on PATH; install {} or set WORKROOM_AGENT_PROGRAM",
            kind.name()
        ))?,
        (None, None) => {
            return Err(
                "agent.kind acp needs the program: set agent.program (WORKROOM_AGENT_PROGRAM)"
                    .into(),
            )
        }
    };
    let program = match kind {
        AgentKind::Copilot => copilot_native(&program).unwrap_or(program),
        _ => program,
    };
    let program_named = match kind {
        _ if from == KindFrom::NoneFound => PathBuf::new(),
        AgentKind::Model => program.clone(),
        _ => program_as_named(named.as_deref().or(usual).unwrap_or_default())
            .unwrap_or_else(|| program.clone()),
    };
    let args =
        match var("WORKROOM_AGENT_ARGS") {
            Some(s) if kind == AgentKind::Claude && !s.trim().is_empty() => return Err(
                "agent.args is for an ACP agent; Claude Code is started by Workroom's own words"
                    .into(),
            ),
            Some(s) if kind == AgentKind::Hermes && !s.trim().is_empty() => return Err(
                "agent.args is not for Hermes Agent: Workroom starts it in its ACP mode by Hermes' own start-up".into(),
            ),
            Some(s) if kind == AgentKind::Model && !s.trim().is_empty() => return Err(
                "agent.args is not for Model only: it runs Workroom's own chat agent".into(),
            ),
            Some(s) if kind == AgentKind::Pi && !s.trim().is_empty() => return Err(
                "agent.args is not for Pi: Workroom starts it through the pi-acp adapter, which starts the launcher"
                    .into(),
            ),
            Some(s) => s.split_whitespace().map(str::to_string).collect(),
            None => kind.acp_args().iter().map(|s| s.to_string()).collect(),
        };
    let login_file = match var("WORKROOM_AGENT_LOGIN_FILE") {
        Some(s) if s == "none" || s.is_empty() => None,
        Some(s) => Some(PathBuf::from(s)),
        None => home_dir
            .zip(kind.sign_in())
            .map(|(h, file)| h.join(file))
            .filter(|p| p.exists()),
    };
    let egress = match var("WORKROOM_AGENT_EGRESS") {
        // A login with no program reaches nothing: nothing runs as it.
        _ if from == KindFrom::NoneFound => vec![],
        Some(s) => proxy::parse_places(&s)?,
        None => kind
            .egress()
            .iter()
            .map(|(h, p)| (h.to_string(), *p))
            .collect(),
    };
    let commands_egress =
        proxy::parse_places(&var("WORKROOM_AGENT_COMMANDS_EGRESS").unwrap_or_default())
            .map_err(|why| format!("agent.commands_egress: {why}"))?;
    let mut extra_ro = Vec::new();
    for item in var("WORKROOM_AGENT_EXTRA_RO")
        .unwrap_or_default()
        .split(',')
        .filter(|s| !s.is_empty())
    {
        let (src, dst) = item.split_once('=').ok_or(format!(
            "WORKROOM_AGENT_EXTRA_RO items are SRC=DST (got {item:?})"
        ))?;
        extra_ro.push((src.to_string(), dst.to_string()));
    }
    for (src, _) in &extra_ro {
        bind_place(src, home_dir, data, login_file.as_deref(), kept)?;
    }
    let hermes = if kind == AgentKind::Hermes {
        if var(MODEL_SERVER_VAR).is_none() {
            return Err(format!(
                "{} runs in Workroom on a model server of your own: add an account with kind = \"hermes\", \
                 base_url and model, and name that account in agent.kinds",
                kind.name()
            ));
        }
        let home =
            home_dir.ok_or("HOME is not set, so Hermes Agent's install cannot be checked")?;
        let home = settled(home);
        let mut private: Vec<PathBuf> = PRIVATE_FOLDERS
            .iter()
            .filter(|n| **n != ".hermes")
            .map(|n| home.join(n))
            .collect();
        private.push(data.to_path_buf());
        private.extend(login_file.iter().cloned());
        private.extend(kept.iter().cloned());
        Some(
            crate::hermes::find(&program, &home, &private)
                .map_err(|why| format!("{HERMES_INSTALL_PROBLEM}{why}"))?,
        )
    } else {
        None
    };
    let pi = if kind == AgentKind::Pi {
        if var(MODEL_SERVER_VAR).is_none() {
            return Err(format!(
                "{} runs in Workroom on a model server of your own: add an account with kind = \"pi\", \
                 base_url and model, and name that account in agent.kinds",
                kind.name()
            ));
        }
        let home = home_dir.ok_or("HOME is not set, so Pi's install cannot be checked")?;
        let home = settled(home);
        let mut private: Vec<PathBuf> = PRIVATE_FOLDERS.iter().map(|n| home.join(n)).collect();
        private.push(data.to_path_buf());
        private.extend(login_file.iter().cloned());
        private.extend(kept.iter().cloned());
        let adapter = find_program(crate::pi::ADAPTER);
        Some(
            crate::pi::find(&program, adapter.as_deref(), &home, &private, &find_program)
                .map_err(|why| format!("{PI_INSTALL_PROBLEM}{why}"))?,
        )
    } else {
        None
    };
    if kind == AgentKind::Model && var(MODEL_SERVER_VAR).is_none() {
        return Err(format!(
            "{} asks a model server of your own or a provider you have a key for: add an account with kind = \
             \"model\" and base_url and model, or api and model, and name that account in agent.kinds",
            kind.name()
        ));
    }
    let args = match (&hermes, &pi) {
        (Some(h), _) => h.args(),
        (_, Some(p)) => p.args(),
        _ => args,
    };
    let mut tools = Vec::new();
    for item in var("WORKROOM_AGENT_TOOLS")
        .unwrap_or_default()
        .split(':')
        .filter(|s| !s.is_empty())
    {
        tools.push(tool_folder(
            item,
            home_dir,
            data,
            login_file.as_deref(),
            kept,
        )?);
    }
    Ok(AgentEntry {
        id: kind.word().into(),
        kind,
        args,
        program,
        program_named,
        login_file,
        egress,
        commands_egress,
        extra_ro,
        tools,
        user_home: home_dir.map(Path::to_path_buf),
        rules: crate::rules::Rules::from_lookup(var)?,
        kept: kept.to_vec(),
        server: None,
        mcp: vec![],
        hermes,
        pi,
    })
}

/// How [`agent_from_lookup`]'s refusal begins when it is Hermes Agent's install that cannot be used (`hermes::find`):
/// an install on this machine, not the settings, so the settings leave that agent out with the words and go on.
pub const HERMES_INSTALL_PROBLEM: &str = "Hermes Agent's install cannot be used: ";

/// The same for Pi's install (`pi::find`): the launcher, the pi-acp adapter or the runtime that runs them.
pub const PI_INSTALL_PROBLEM: &str = "Pi's install cannot be used: ";

/// Set, by the settings, for an agent that runs as a local-model account, or as a Model only account with a key:
/// Hermes Agent, Pi and Model only run only as one ([`AgentKind::needs_model_server`]). Never read from the
/// environment of the program itself.
pub const MODEL_SERVER_VAR: &str = "WORKROOM_AGENT_MODEL_SERVER";

#[cfg(test)]
mod tests;
