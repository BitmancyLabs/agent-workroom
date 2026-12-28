//! One session behind one fence: the five jobs of the fence interface, as its caller uses them.
//!
//! | Job | Call |
//! |---|---|
//! | start a session in a fence | [`Session::start`]: the session gets its own folder on the host side and an empty work copy in it |
//! | pass files in | [`Session::hand_in`]: a host folder into the work copy (`copy::copy_in`). [`Session::hand_in_more`] gives a further folder a work copy of its own |
//! | run a command in it | [`Session::command`]: a ready [`Command`] that starts a program behind this session's fence. Its three standard streams are the caller's to wire, so input and output are streams |
//! | pass files out | [`Session::take_back`]: what the agent wrote comes back (`copy::copy_out`); [`Session::take_back_more`] for a further folder. The [`Receipt`] it returns can be made nowhere else: code that will only act on a folder that came back through this path asks for one |
//! | stop it | [`Session::stop`] ends what still runs in the session's scopes; [`Session::discard`] removes its folder's contents |
//! | report what the fence is | [`Session::describe`], in the words the page shows |
//!
//! The caller names the backend. Behind [`Backend::Bwrap`] every command is started by running
//! the `workroom-fence` program (`workroom-fence run ...`), never by building a fence inside the caller's own process:
//! the descriptors a fence needs are then made in a process with one thread, and nothing the caller has open
//! reaches the fenced program. Behind [`Backend::None`] the command is started as this user's own, and only if the
//! person's choice is handed in (`none::Chosen`); the session says "not fenced" wherever it is described. Such a session
//! is asked for as any other: of what a fence shows, its program is told the host's own places (`none::Places`), a
//! scope holds its memory and ends it, and what only a fence can hold is said in its description as not held.
//!
//! The session's folder (`dir`) is made by the caller: empty, this user's alone. In it: `work/` (the work copy),
//! `status/N` (one record file for each command started behind a fence), `scratch/` (each command's `/tmp` and
//! `/var/tmp` while it runs, unless the caller keeps them elsewhere: [`Start::scratch`]), `sock/` (the folder for the relay's
//! socket, when a relay is asked for; the caller starts the relay there), and `hand-in.list`. With further folders also
//! `more/NAME` (the work copy of each) and `more-NAME.list`.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

use crate::bwrap::{self, Caps, Relay, Scope, Spec};
use crate::scratch::{self, Scratch};
use crate::{copy, env, none, pause, remove, sys, Backend};

/// The program that stops a scope, by absolute path (never looked up).
pub const SYSTEMCTL: &str = "/usr/bin/systemctl";
const LIST_NAME: &str = "hand-in.list";
/// The folder in the session's own that holds the further work copies.
const MORE: &str = "more";

/// Why a call on a session did not do its job.
#[derive(Debug)]
pub enum Error {
    /// Refused before anything was changed; the reason is in words to show.
    Refused(String),
    /// A copy in or out that did not finish (`copy::Error` says whether anything changed).
    Copy(copy::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Refused(why) => write!(f, "refused: {why}"),
            Error::Copy(copy::Error::Refused(why)) => write!(f, "refused: {why}"),
            Error::Copy(copy::Error::PartWay(why)) => write!(f, "stopped part-way: {why}"),
        }
    }
}

impl std::error::Error for Error {}

fn refused<T>(why: impl Into<String>) -> Result<T, Error> {
    Err(Error::Refused(why.into()))
}

/// What a session is started with.
#[derive(Debug, Clone)]
pub struct Start {
    /// The boundary.
    pub backend: Backend,
    /// The agent this session is for, by the name an allowance uses.
    pub agent: String,
    /// This session's own folder on the host side: it exists, is empty, and is this user's alone (mode 0700).
    pub dir: PathBuf,
    /// The `workroom-fence` program, by absolute path. Needed behind a fence.
    pub fence_bin: PathBuf,
    /// A login folder kept for the agent, writable inside the fence.
    pub login_dir: Option<PathBuf>,
    /// Show the work copy read-only inside the fence. Nothing the fenced program does changes it then, so
    /// there is nothing to take back from such a session.
    pub work_read_only: bool,
    /// Show the work copy at the one place that is the same for every session (`bwrap::SANDBOX_WORK`).
    pub work_same_place: bool,
    /// Reserve `sock/` for a relay socket named `relay.sock` and bind it into the fence. Without it the fenced
    /// program has no way out to the network at all.
    pub relay: bool,
    /// Start the `socat` bridge inside the fence (needs `relay`).
    pub socat_bridge: bool,
    /// With the bridge, its second port too (`bwrap::SANDBOX_WORKROOM_URL`), for Workroom's own tools.
    pub workroom_port: bool,
    /// With the bridge, tell the proxy which processes it is before the program begins (`bwrap::Spec::say_bridge`):
    /// for a proxy that gives tunnels to the program itself alone (`proxy::Proxy::start_checked`).
    pub say_bridge: bool,
    /// The fenced program may make sandboxes of its own (`bwrap::Spec::nested`): only for a project's check that
    /// the person allowed it.
    pub nested: bool,
    /// The fenced program is Claude Code, which puts each command it runs in a sandbox of its own
    /// (`bwrap::Spec::claude_commands`). Its managed settings must be among `ro_binds`.
    pub claude_commands: bool,
    /// More read-only binds, each (source, destination).
    pub ro_binds: Vec<(String, String)>,
    /// Variables set for the program, after the fixed ones. Never a secret: behind bubblewrap these values are
    /// on the launcher's command line, where other programs of this user can read them.
    pub env: BTreeMap<String, String>,
    /// Run each command in a systemd scope with these limits; the unit's name is made here for each command.
    pub scope: Option<Scope>,
    /// The bubblewrap to run, by absolute path; the default one when `None`.
    pub bwrap: Option<PathBuf>,
    /// Where `node` is, when the caller knows.
    pub node_bin: Option<PathBuf>,
    /// Where the scratch folder of each command is made ([`crate::scratch`]): its `/tmp` and `/var/tmp`, on the disk
    /// this folder is on. A folder of the caller's for nothing else, made when it is not there; `scratch` in `dir`
    /// unless the caller names another.
    pub scratch: PathBuf,
    /// The home folder may be on the disk too (`bwrap::Spec::home_on_disk`): for a run that is given no key and no
    /// sign-in. The fence keeps it in memory all the same when it is given one.
    pub home_on_disk: bool,
    /// Folders right below `/tmp` that stay in memory (`bwrap::Spec::memory_dirs`).
    pub memory_dirs: Vec<String>,
    /// Hold the Node debugger's port before the program begins (`bwrap::Spec::hold_inspector`): the absolute path, as it
    /// is inside the fence, of the `workroom` binary that holds it and then becomes the program. `None` holds nothing.
    pub hold_inspector: Option<String>,
    /// How much one copy in or out may carry.
    pub limits: copy::Limits,
    /// For [`Backend::None`] only: the person's choice that allows it.
    pub chosen: Option<none::Chosen>,
}

impl Start {
    /// A start with nothing asked for beyond the backend, the agent and the folder.
    pub fn new(backend: Backend, agent: &str, dir: &Path, fence_bin: &Path) -> Start {
        Start {
            backend,
            agent: agent.to_string(),
            dir: dir.to_path_buf(),
            fence_bin: fence_bin.to_path_buf(),
            login_dir: None,
            work_read_only: false,
            work_same_place: false,
            relay: false,
            socat_bridge: false,
            workroom_port: false,
            say_bridge: false,
            nested: false,
            claude_commands: false,
            ro_binds: Vec::new(),
            env: BTreeMap::new(),
            scope: None,
            bwrap: None,
            node_bin: None,
            scratch: dir.join("scratch"),
            home_on_disk: false,
            memory_dirs: Vec::new(),
            hold_inspector: None,
            limits: copy::Limits::default(),
            chosen: None,
        }
    }
}

/// A command ready to be started, and where its record will be.
#[derive(Debug)]
pub struct Run {
    /// Start it with the streams you want; it has its environment and working folder set.
    pub command: Command,
    /// The record file of this command (behind a fence), for [`Session::outcome`]. Read by the session only: a
    /// caller asks the session how the command ended, whatever the backend.
    status_file: Option<PathBuf>,
    /// The systemd scope this one command runs in, when the session asked for one.
    unit: Option<String>,
    /// This command's `/tmp` and `/var/tmp` (behind a fence), removed when this is dropped.
    scratch: Option<Scratch>,
}

impl Run {
    /// The systemd scope this one command runs in, where one was asked for.
    pub fn unit(&self) -> Option<&str> {
        self.unit.as_deref()
    }

    /// The folder on this machine with the command's scratch files, behind a fence. It is removed, with all that is in
    /// it, when this value is dropped: keep it until the command has ended, and drop it then.
    pub fn scratch_dir(&self) -> Option<PathBuf> {
        self.scratch.as_ref().map(Scratch::dir)
    }
}

/// How a command ended, with the fence's own endings told apart from the program's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The program ran and ended with this code.
    Program(i32),
    /// The fence refused or could not be built. The program was not started.
    Fence(String),
    /// Ended by this signal before an exit code was recorded: the fence or the session ended it (a stop, a session
    /// that ended under it). A program that ends by a signal while it runs is `Program(128 + N)` on every backend.
    Killed(i32),
    /// The command ended with this code and no record says whose it is: this bubblewrap keeps none, or the
    /// record has no ending in it. On a bubblewrap that keeps records the second is bubblewrap's own failure
    /// after the fence's first process was made (a bind it could not make, a program it could not start):
    /// measured on 0.6.1, which writes the ending only for a program that ran. Never to be read as the
    /// program's exit code.
    Unrecorded(i32),
}

/// The record of one [`Session::take_back`]. It has no public maker, so code that is handed one knows that this
/// host folder came back through that path. Nothing asks for one yet. Until something does, it proves nothing by itself, because `copy::copy_out` and the `copy-out`
/// command write host folders without one.
#[derive(Debug)]
pub struct Receipt {
    host: PathBuf,
    report: copy::OutReport,
    list_behind: Option<String>,
}

impl Receipt {
    /// The host folder that was written.
    pub fn host(&self) -> &Path {
        &self.host
    }

    /// What was written, removed and left out.
    pub fn report(&self) -> &copy::OutReport {
        &self.report
    }

    /// `Some(why)` when the hand-in list could not be brought up to date after this copy. The host lost
    /// nothing. The next take-back will read the files this one wrote as changed on the host and leave them,
    /// naming each: the agent's later work on those files then stays in the work copy.
    pub fn list_behind(&self) -> Option<&str> {
        self.list_behind.as_deref()
    }
}

/// What a session's fence is, for a person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Description {
    pub backend: Backend,
    /// The words the page shows beside the session.
    pub label: &'static str,
    /// What holds and what does not, one plain line each.
    pub lines: Vec<String>,
}

/// One agent session and its boundary.
#[derive(Debug)]
pub struct Session {
    backend: Backend,
    agent: String,
    dir: PathBuf,
    work: PathBuf,
    fence_bin: PathBuf,
    spec: Spec,
    scratch: PathBuf,
    limits: copy::Limits,
    caps: Option<Caps>,
    chosen: Option<none::Chosen>,
    id: String,
    host: Option<PathBuf>,
    /// The further folders handed in, by the names of their work copies.
    more: BTreeMap<String, PathBuf>,
    runs: u32,
    units: Vec<String>,
}

impl Session {
    /// Job 1. Nothing is started yet behind bubblewrap (a fence there lives as long as each command). Checked
    /// now: the choice where there is no fence; that the fence program is there and the bubblewrap can be
    /// asked what it offers; that the session's folder is private and empty; that the session's folder and the
    /// login folder are named so that the name reads the same from everywhere. The login folder itself, the
    /// binds and the relay's socket are checked by the fence each time a command starts, and a refusal there
    /// is reported by [`Session::outcome`].
    pub fn start(start: Start) -> Result<Session, Error> {
        if start.agent.trim().is_empty() {
            return refused("a session is for a named agent");
        }
        // The folder is opened here and named again to the fence program, which runs elsewhere: a relative
        // name would be read from two places. An absolute name that is not tidy is one folder to both (it is
        // opened here with no link followed, so where it opens the kernel and the text agree), but the status
        // file the session then names inside it has an untidy name too, and the fence refuses that. A `/` at the end is refused with the rest, though it alone would not have that effect (joining onto it
        // adds no second `/`): the rule is one, the name is its own tidied form.
        if !bwrap::is_tidy_absolute(&start.dir) {
            return refused(format!(
                "the session folder must be named by an absolute path with no `.`, no `..`, no doubled `/` and no `/` at its end (got {})",
                start.dir.display()
            ));
        }
        let caps = match start.backend {
            Backend::None => {
                if start.chosen.is_none() {
                    return refused(format!(
                        "starting {:?} outside a fence needs the person's choice of that, and none was given",
                        start.agent
                    ));
                }
                // Each of these is there only inside a fence, and the caller would count on it.
                if start.socat_bridge
                    || start.workroom_port
                    || start.say_bridge
                    || start.nested
                    || start.claude_commands
                    || start.work_same_place
                    || start.hold_inspector.is_some()
                {
                    return refused("the bridge, a held port, the one place of the work copy and sandboxes inside are parts of a fence; a session that is not fenced has none");
                }
                None
            }
            Backend::Bwrap => {
                let meta = std::fs::metadata(&start.fence_bin);
                if !start.fence_bin.is_absolute() || !meta.is_ok_and(|m| m.is_file()) {
                    return refused(format!(
                        "the fence program must be named by an absolute path to a file (got {})",
                        start.fence_bin.display()
                    ));
                }
                if start.socat_bridge && !start.relay {
                    return refused("the bridge needs a relay");
                }
                if start.say_bridge && !start.socat_bridge {
                    return refused("saying who the bridge is needs the bridge");
                }
                if start.workroom_port && !start.socat_bridge {
                    return refused("the bridge's second port needs the bridge");
                }
                let program = start
                    .bwrap
                    .clone()
                    .unwrap_or_else(|| PathBuf::from(bwrap::DEFAULT_BWRAP));
                // The session's folder holds the work copy. A program named inside it, or inside the login
                // folder, could be the agent's own file, and both programs are run on this machine outside any
                // fence: the fence program for every command, the bubblewrap already here, to be asked.
                // The login folder's name is judged here, from this working directory, and read again by
                // the fence program for every command, from the session's folder: the two must be one folder.
                let login_untidy = start
                    .login_dir
                    .as_deref()
                    .is_some_and(|login| !bwrap::is_tidy_absolute(login));
                if login_untidy {
                    return refused(format!(
                        "the login folder must be named by an absolute path with no `.`, no `..`, no doubled `/` and no `/` at its end (got {})",
                        start.login_dir.as_deref().unwrap_or(Path::new("")).display()
                    ));
                }
                // The same holds for the scratch folder, which the fence program is given by name for every command.
                if !bwrap::is_tidy_absolute(&start.scratch) {
                    return refused(format!(
                        "the folder for scratch files must be named by an absolute path with no `.`, no `..`, no doubled `/` and no `/` at its end (got {})",
                        start.scratch.display()
                    ));
                }
                let mut writable = vec![start.dir.as_path(), start.scratch.as_path()];
                writable.extend(start.login_dir.as_deref());
                bwrap::check_program_place("the fence program", &start.fence_bin, &writable)
                    .map_err(|e| Error::Refused(e.to_string()))?;
                Some(Caps::read(&program, &writable).map_err(|e| Error::Refused(e.to_string()))?)
            }
        };
        let shown = start.dir.display();
        let dir = sys::open_dir_readable(&start.dir).map_err(|e| {
            Error::Refused(format!("the session folder {shown} cannot be opened as a folder, with no link in its path: {e}"))
        })?;
        let meta = sys::meta_of(&dir)
            .map_err(|e| Error::Refused(format!("the session folder {shown}: {e}")))?;
        if meta.uid != sys::uid() || meta.mode & 0o077 != 0 {
            return refused(format!(
                "the session folder {shown} must be this user's alone (mode 0700)"
            ));
        }
        let empty = sys::is_empty_dir(&dir)
            .map_err(|e| Error::Refused(format!("the session folder {shown}: {e}")))?;
        if !empty {
            return refused(format!("the session folder {shown} must be empty"));
        }
        let mut made = vec!["work"];
        if start.backend != Backend::None {
            made.push("status");
        }
        if start.relay {
            made.push("sock");
        }
        for (done, name) in made.iter().enumerate() {
            if let Err(e) = sys::mkdir_at(&dir, name.as_ref(), 0o700) {
                // A refused start leaves nothing behind.
                for earlier in &made[..done] {
                    let _ = sys::rmdir_at(&dir, earlier.as_ref());
                }
                return refused(format!(
                    "cannot make {name} in the session folder {shown}: {e}"
                ));
            }
        }
        let id = format!("{:x}-{:x}", std::process::id(), meta.ino);
        let work = start.dir.join("work");
        let spec = Spec {
            work_copy: work.clone(),
            more_work: Vec::new(),
            work_read_only: start.work_read_only,
            work_same_place: start.work_same_place,
            login_dir: start.login_dir,
            relay: start.relay.then(|| Relay {
                dir: start.dir.join("sock"),
                name: "relay.sock".to_string(),
            }),
            extra_ro_binds: start.ro_binds,
            env: start.env,
            socat_bridge: start.socat_bridge,
            workroom_port: start.workroom_port,
            say_bridge: start.say_bridge,
            nested: start.nested,
            claude_commands: start.claude_commands,
            scope: start.scope,
            node_bin: start.node_bin,
            bwrap: start.bwrap,
            status_file: None,
            scratch: None,
            home_on_disk: start.home_on_disk,
            memory_dirs: start.memory_dirs,
            hold_inspector: start.hold_inspector,
        };
        Ok(Session {
            scratch: start.scratch,
            backend: start.backend,
            agent: start.agent,
            dir: start.dir,
            work,
            fence_bin: start.fence_bin,
            spec,
            limits: start.limits,
            caps,
            chosen: start.chosen,
            id,
            host: None,
            more: BTreeMap::new(),
            runs: 0,
            units: Vec::new(),
        })
    }

    pub fn backend(&self) -> Backend {
        self.backend
    }

    /// The work copy: the folder the session's programs start in, and with the further ones ([`Session::more_copy`])
    /// all of the host's that they can write.
    pub fn work_copy(&self) -> &Path {
        &self.work
    }

    /// The work copy of the further folder handed in as `name`. To the session's programs it is `../more/NAME`.
    pub fn more_copy(&self, name: &str) -> Option<PathBuf> {
        self.more
            .contains_key(name)
            .then(|| self.dir.join(MORE).join(name))
    }

    /// The folders the sandbox was made with that lie right below `place` in it, read-only: each one's name there, and
    /// the folder of this machine that it shows.
    pub fn shown_below(&self, place: &str) -> Vec<(String, PathBuf)> {
        let binds = self.spec.extra_ro_binds.iter();
        let below = |(source, at): &(String, String)| {
            let name = at.strip_prefix(place)?.strip_prefix('/')?;
            (!name.is_empty() && !name.contains('/')).then(|| (name.into(), source.into()))
        };
        binds.filter_map(below).collect()
    }

    /// Where the relay's socket folder is, when the session has one. The caller starts the relay there.
    pub fn sock_dir(&self) -> Option<&Path> {
        self.spec.relay.as_ref().map(|r| r.dir.as_path())
    }

    fn list_path(&self) -> PathBuf {
        self.dir.join(LIST_NAME)
    }

    /// The environment of the process this session starts on the host side, by the allowed-list rule: nothing
    /// of the caller's own environment beyond the fixed list goes on, and `keep` names by name.
    fn outer_env(
        &self,
        keep: &[&str],
        set: &BTreeMap<String, String>,
    ) -> Result<BTreeMap<String, String>, Error> {
        outer_env(keep, set)
    }

    /// The limits of the copies made from now on, in and out: what may be carried follows the folder, and a session's
    /// folder grows with the work brought back into it.
    pub fn set_limits(&mut self, limits: copy::Limits) {
        self.limits = limits;
    }

    /// Job 3, in: fill the empty work copy from `host`. Once for a session.
    pub fn hand_in(&mut self, host: &Path) -> Result<copy::InReport, Error> {
        if self.host.is_some() {
            return refused("this session's work copy has been filled already");
        }
        self.host_of_its_own(host)?;
        let report = fill(host, &self.work, &self.list_path(), &self.limits)?;
        self.host = Some(host.to_path_buf());
        Ok(report)
    }

    /// Job 3, in, for a further folder: give `host` a work copy of its own, called `name`. The commands started after
    /// this one can write it as they can the work copy. The limits are for each copy by itself.
    pub fn hand_in_more(&mut self, name: &str, host: &Path) -> Result<copy::InReport, Error> {
        if !plain_name(name) {
            return refused(format!(
                "a further work copy needs a plain name of letters, digits, `.`, `-` and `_` that does not begin with `.` or `-` (got {name:?})"
            ));
        }
        if self.more.contains_key(name) {
            return refused(format!("a further work copy is called {name:?} already"));
        }
        self.host_of_its_own(host)?;
        let dir = sys::open_dir_readable(&self.dir)
            .and_then(|top| {
                match sys::mkdir_at(&top, MORE.as_ref(), 0o700) {
                    Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e),
                    _ => {}
                }
                let more = self.dir.join(MORE);
                sys::mkdir_at(&sys::open_dir_readable(&more)?, name.as_ref(), 0o700)?;
                Ok(more.join(name))
            })
            .map_err(|e| Error::Refused(format!("cannot make the work copy {name:?}: {e}")))?;
        let report = fill(host, &dir, &self.more_list_path(name), &self.limits)?;
        self.more.insert(name.to_string(), host.to_path_buf());
        self.spec.more_work.push(dir);
        Ok(report)
    }

    /// Refuse a host folder that is one handed in already, or lies in one, or holds one: the same files would come back
    /// from two work copies, and the later would undo the earlier.
    fn host_of_its_own(&self, host: &Path) -> Result<(), Error> {
        let real = |path: &Path| {
            std::fs::canonicalize(path)
                .map_err(|e| Error::Refused(format!("the host folder {}: {e}", path.display())))
        };
        for other in self.host.iter().chain(self.more.values()) {
            let (new, old) = (real(host)?, real(other)?);
            if new.starts_with(&old) || old.starts_with(&new) {
                return refused(format!(
                    "{} and {} must not be inside one another: each work copy is of a folder of its own",
                    host.display(),
                    other.display()
                ));
            }
        }
        Ok(())
    }

    fn more_list_path(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{MORE}-{name}.list"))
    }

    /// Job 2: a command that starts `argv` behind this session's fence. The caller sets its three streams,
    /// starts it, owns the child, and asks [`Session::outcome`] when it has ended. Where there is no fence, whether the
    /// person's choice still stands is the caller's to look at before each command: it was handed in once.
    pub fn command(&mut self, argv: &[OsString]) -> Result<Run, Error> {
        if argv.is_empty() || argv[0].is_empty() {
            return refused("no command was given");
        }
        self.runs += 1;
        let n = self.runs;
        match self.backend {
            Backend::None => {
                let places = none::Places::new(&self.spec.extra_ro_binds);
                let here = |word: &OsString| match word.to_str() {
                    Some(word) => places.here(word).into(),
                    None => word.clone(),
                };
                let mut env: BTreeMap<String, String> = self
                    .spec
                    .env
                    .iter()
                    .map(|(name, value)| (name.clone(), places.here(value)))
                    .collect();
                env.insert(MARK.to_string(), self.id.clone());
                let (scope, unit) = self.scope_of(n);
                let argv: Vec<OsString> = scope
                    .as_ref()
                    .map(Scope::argv)
                    .unwrap_or_default()
                    .into_iter()
                    .chain(argv.iter().map(here))
                    .collect();
                // The program is this user's own, so it may have the two names that find the user's manager.
                let mut command = Command::new(&argv[0]);
                command
                    .args(&argv[1..])
                    .current_dir(&self.work)
                    .env_clear()
                    .envs(self.outer_env(&MANAGER_ENV, &env)?);
                self.units.extend(unit.clone());
                Ok(Run {
                    command,
                    status_file: None,
                    unit,
                    scratch: None,
                })
            }
            Backend::Bwrap => {
                let status = self.new_record(n)?;
                let scratch =
                    scratch::make(&self.scratch, &format!("{}-{n}", self.id)).map_err(|e| {
                        Error::Refused(format!(
                            "the folder for scratch files could not be made in {}: {e}",
                            self.scratch.display()
                        ))
                    })?;
                let mut spec = self.spec.clone();
                spec.status_file = Some(status.clone());
                spec.scratch = Some(scratch.dir());
                let unit;
                (spec.scope, unit) = self.scope_of(n);
                // systemd-run finds this user's manager through these two; nothing else of the caller's
                // environment beyond the fixed list reaches the launcher, and none of it reaches the program.
                let keep: &[&str] = if unit.is_some() { &MANAGER_ENV } else { &[] };
                let mut command = Command::new(&self.fence_bin);
                command
                    .arg("run")
                    .args(spec.to_options())
                    .arg("--")
                    .args(argv)
                    .current_dir(&self.dir)
                    .env_clear()
                    .envs(self.outer_env(keep, &BTreeMap::new())?);
                if let Some(unit) = &unit {
                    self.units.push(unit.clone());
                }
                Ok(Run {
                    command,
                    status_file: Some(status),
                    unit,
                    scratch: Some(scratch),
                })
            }
        }
    }

    /// Where a place that a fence would show is for this session's program: the host's own path where there is no fence
    /// ([`none::Places::here`]), and the same word behind one.
    pub fn here(&self, word: &str) -> String {
        match self.backend {
            Backend::Bwrap => word.to_string(),
            Backend::None => none::Places::new(&self.spec.extra_ro_binds).here(word),
        }
    }

    /// The scope that command `n` runs in, with its name.
    fn scope_of(&self, n: u32) -> (Option<Scope>, Option<String>) {
        let unit = format!("workroom-s-{}-{n}.scope", self.id);
        let scope = self.spec.scope.clone().map(|scope| Scope {
            unit: Some(unit.clone()),
            ..scope
        });
        let named = scope.is_some().then_some(unit);
        (scope, named)
    }

    /// The empty record file of command `n`.
    fn new_record(&self, n: u32) -> Result<PathBuf, Error> {
        let status = self.dir.join("status").join(n.to_string());
        write_new(&status, "").map_err(|e| {
            Error::Refused(format!(
                "the record file {} could not be made: {e}",
                status.display()
            ))
        })?;
        Ok(status)
    }

    /// How the command of `run` ended, given the status its child ended with.
    pub fn outcome(&self, run: &Run, status: ExitStatus) -> Outcome {
        let record = run
            .status_file
            .as_ref()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .unwrap_or_default();
        if let Some(reason) = fence_refusal(&record) {
            return Outcome::Fence(reason);
        }
        if let Some(code) = recorded_exit(&record) {
            return Outcome::Program(code);
        }
        if let Some(signal) = status.signal() {
            return Outcome::Killed(signal);
        }
        let code = status.code().unwrap_or(-1);
        // A bubblewrap keeps a record when it offers to.
        let records = self.caps.as_ref().is_some_and(|c| c.json_status_fd);
        match self.backend {
            Backend::None => Outcome::Program(code),
            _ if records && !record.contains("\"child-pid\"") => Outcome::Fence(format!(
                "the fence ended with {code} before it started the program"
            )),
            _ => Outcome::Unrecorded(code),
        }
    }

    /// Job 3, out: what the agent wrote comes back to the folder that was handed in, by the rules of `copy`.
    pub fn take_back(&mut self) -> Result<Receipt, Error> {
        let Some(host) = self.host.clone() else {
            return refused(
                "nothing was handed in, so there is no folder to take anything back to",
            );
        };
        bring_back(&self.work, host, &self.list_path(), &self.limits)
    }

    /// Job 3, out, for the further folder that was handed in as `name`. Each folder comes back by itself: one that is
    /// refused leaves the others as they are.
    pub fn take_back_more(&mut self, name: &str) -> Result<Receipt, Error> {
        let (Some(work), Some(host)) = (self.more_copy(name), self.more.get(name).cloned()) else {
            return refused(format!("no further folder was handed in as {name:?}"));
        };
        bring_back(&work, host, &self.more_list_path(name), &self.limits)
    }

    /// Job 4: end what still runs in this session's scopes. Returns the scopes that were running and are
    /// stopped. Behind bubblewrap a command started without a scope is the caller's child: ending that child ends
    /// the fence and everything in it (bubblewrap is started with "die with the parent"), and this call does not
    /// reach it.
    pub fn stop(&mut self) -> Vec<String> {
        let mut stopped = Vec::new();
        for unit in std::mem::take(&mut self.units) {
            if stop_unit(&unit) {
                stopped.push(unit);
            }
        }
        // After the scopes: a scope whose programs are ended first is gone by itself, and is not named as stopped.
        self.end_left();
        stopped
    }

    /// Where there is no fence: end what the session's programs left running. A fence ends that with its program.
    pub fn end_left(&self) {
        if self.backend == Backend::None {
            pause::end_marked(&format!("{MARK}={}", self.id));
        }
    }

    /// Remove everything in the session's folder: the work copy, the records, the list. Call it after
    /// [`Session::stop`]. The folder itself stays (the caller made it). Whatever an agent left in its work copy
    /// goes: folders it took the permission bits from, and trees nested deeper than can be held open
    /// ([`crate::remove`]). No link is followed. On an error something is left; the error
    /// names it.
    pub fn discard(mut self) -> Result<(), Error> {
        self.stop();
        let top = sys::open_dir_readable(&self.dir)
            .map_err(|e| Error::Refused(format!("the session folder cannot be opened: {e}")))?;
        remove::empty_dir(&top).map(|_| ()).map_err(|e| {
            Error::Refused(format!("in the session folder {}: {e}", self.dir.display()))
        })
    }

    /// Job 5: what this session's fence is.
    pub fn describe(&self) -> Result<Description, Error> {
        let lines = match self.backend {
            Backend::Bwrap => {
                // The report runs the bubblewrap again: under the same rule, with the same folders, as the start.
                let mut writable = vec![self.dir.as_path(), self.scratch.as_path()];
                writable.extend(self.spec.login_dir.as_deref());
                let mut lines =
                    bwrap::describe(&self.spec.bwrap_path(), &writable, Some(&self.spec))
                        .map_err(|e| Error::Refused(e.to_string()))?;
                lines.remove(0);
                // As the fence program will judge it: it is given a scratch folder for every command.
                let in_memory = Spec {
                    scratch: Some(self.scratch.clone()),
                    ..self.spec.clone()
                }
                .home_in_memory();
                lines.push(format!(
                    "scratch files: /tmp and /var/tmp are new folders on the disk for each command, seen by no other sandbox and removed at its end; its home folder {} is {}",
                    bwrap::SANDBOX_HOME,
                    if in_memory {
                        "kept in memory"
                    } else {
                        "with them on the disk, as nothing here is given a key or a sign-in"
                    }
                ));
                lines.push(match &self.spec.relay {
                    Some(_) => "network: only through the relay socket of this session".to_string(),
                    None => "network: none".to_string(),
                });
                if self.spec.work_read_only {
                    lines.push(
                        "work copy: read-only in this session; the program cannot change, add or remove a file in it"
                            .to_string(),
                    );
                }
                if self.spec.work_same_place {
                    lines.push(format!(
                        "work copy: shown at {}, the same place in every such session",
                        bwrap::SANDBOX_WORK
                    ));
                }
                lines.extend(self.more.iter().map(|(name, host)| {
                    let how = match self.spec.work_read_only {
                        true => "read-only",
                        false => "writable",
                    };
                    format!(
                        "also sees: a work copy of {} at ../{MORE}/{name} ({how})",
                        host.display()
                    )
                }));
                if let Some(login) = &self.spec.login_dir {
                    lines.push(format!(
                        "also sees: its login folder {} (writable)",
                        login.display()
                    ));
                }
                for (src, dst) in &self.spec.extra_ro_binds {
                    lines.push(format!("also sees: {src} at {dst} (read-only)"));
                }
                if let Some(node) = &self.spec.node_bin {
                    lines.push(format!(
                        "also sees: the node program {} at /usr/local/bin/node (read-only)",
                        node.display()
                    ));
                }
                lines
            }
            Backend::None => {
                let mut lines = vec![format!(
                    "no sandbox: {:?} runs as you, with your reach on this computer: its files, its network and its other programs. Only its starting folder and its environment are set",
                    self.agent
                )];
                lines.extend(self.chosen.iter().map(|c| format!("chosen: {}", c.words())));
                lines.push(
                    "work copy: it starts in a copy of the project, and nothing keeps it there"
                        .to_string(),
                );
                if self.spec.work_read_only {
                    lines.push(
                        "work copy: what it changes there is not kept, but nothing stops it from changing files elsewhere"
                            .to_string(),
                    );
                }
                lines.extend(self.more.iter().map(|(name, host)| {
                    format!(
                        "work copy: {} has one of its own at ../{MORE}/{name}",
                        host.display()
                    )
                }));
                lines.push(match &self.spec.scope {
                    Some(scope) => format!(
                        "limits: {} of memory and {} processes for each command; what it leaves running ends with the session",
                        scope.memory_max, scope.tasks_max
                    ),
                    None => "limits: none; what it leaves running is ended after it, unless it was started so as not to be found"
                        .to_string(),
                });
                lines
            }
        };
        Ok(Description {
            backend: self.backend,
            label: self.backend.label(),
            lines,
        })
    }
}

/// Is `name` one that a folder, a list file and a path can be made of as it is?
fn plain_name(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    !name.is_empty()
        && name.len() <= 100
        && !name.starts_with(['.', '-'])
        && name.chars().all(plain)
}

/// Fill the empty folder `work` from `host`, and write the hand-in list to `list`.
fn fill(
    host: &Path,
    work: &Path,
    list: &Path,
    limits: &copy::Limits,
) -> Result<copy::InReport, Error> {
    let (handed, report) = copy::copy_in(host, work, limits).map_err(Error::Copy)?;
    write_new(list, &handed.render()).map_err(|e| {
        Error::Refused(format!(
            "the hand-in list could not be written ({e}); discard this session"
        ))
    })?;
    Ok(report)
}

/// Take what the agent wrote in `work` back into `host`, against the hand-in list at `list_path`, and bring that up to
/// date.
fn bring_back(
    work: &Path,
    host: PathBuf,
    list_path: &Path,
    limits: &copy::Limits,
) -> Result<Receipt, Error> {
    let list = std::fs::read_to_string(list_path)
        .map_err(|e| e.to_string())
        .and_then(|text| copy::List::parse(&text))
        .map_err(|why| Error::Refused(format!("the hand-in list cannot be used: {why}")))?;
    let (report, new_list) =
        copy::copy_out(work, &host, Some(&list), limits, None).map_err(Error::Copy)?;
    // If this write fails the list is one copy behind: the next copy then reads the files it already took
    // as changed on the host and leaves them, which loses nothing. The receipt says so.
    let list_behind = new_list.and_then(|new_list| {
        replace(list_path, &new_list.render())
            .err()
            .map(|e| e.to_string())
    });
    Ok(Receipt {
        host,
        report,
        list_behind,
    })
}

/// The environment of a process a session starts on the host side, by the allowed-list rule: nothing of the
/// caller's own environment beyond the fixed list goes on, and `keep` names by name.
fn outer_env(
    keep: &[&str],
    set: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, Error> {
    let plan = env::Plan {
        keep: keep.iter().map(|s| s.to_string()).collect(),
        harness: set.clone(),
        ..env::Plan::default()
    };
    env::for_child(&env::inherited_from_process(), &plan, &env::OWNED_PREFIXES).map_err(|bad| {
        Error::Refused(format!(
            "the environment for the command is refused ({} name(s))",
            bad.len()
        ))
    })
}

/// In the environment of every program of a session with no fence: which session it is of ([`Session::end_left`]).
const MARK: &str = "WORKROOM_SESSION";

/// systemd-run and systemctl find this user's manager through these two.
const MANAGER_ENV: [&str; 2] = ["XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"];

/// Stop a systemd unit of this user's; true when systemctl says it did.
fn stop_unit(unit: &str) -> bool {
    let env = outer_env(&MANAGER_ENV, &BTreeMap::new()).unwrap_or_default();
    Command::new(SYSTEMCTL)
        .args(["--user", "stop", unit])
        .env_clear()
        .envs(&env)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// A new file of this user's alone with `text` in it. Fails if the name is taken.
fn write_new(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(text.as_bytes())
}

/// Put `text` in place of the file at `path` in one step.
fn replace(path: &Path, text: &str) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".tmp-{}", std::process::id()));
    let tmp = PathBuf::from(tmp);
    let _ = std::fs::remove_file(&tmp);
    write_new(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// The text of the JSON string that starts at the opening quote `at` in `line`.
fn json_string(line: &str, at: usize) -> Option<String> {
    let mut out = String::new();
    let mut chars = line[at..].chars();
    if chars.next()? != '"' {
        return None;
    }
    loop {
        match chars.next()? {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                }
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
}

/// The reason in the line `workroom-fence` writes when it ends by itself, if the record has one.
fn fence_refusal(record: &str) -> Option<String> {
    let line = record.lines().find(|l| l.contains("\"workroom-fence\":"))?;
    let reason = line
        .find("\"reason\": ")
        .and_then(|at| json_string(line, at + "\"reason\": ".len()));
    Some(reason.unwrap_or_else(|| "the fence refused (its record gives no reason)".to_string()))
}

/// The exit code in bubblewrap's last `exit-code` record, if the record has one.
fn recorded_exit(record: &str) -> Option<i32> {
    recorded_number(record, "exit-code")
}

/// The number in the last record line with `key`, if there is one.
fn recorded_number(record: &str, key: &str) -> Option<i32> {
    let quoted = format!("\"{key}\"");
    let line = record.lines().rev().find(|l| l.contains(&quoted))?;
    let rest = &line[line.find(&quoted)? + quoted.len()..];
    let digits: String = rest
        .chars()
        .skip_while(|c| *c == ':' || c.is_whitespace())
        .take_while(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_tells_the_fences_own_ending_from_the_programs() {
        let refused = "{ \"workroom-fence\": \"refused\", \"exit-code\": 70, \"reason\": \"workroom-fence: refused: \\\"x\\\" is a link; nothing was started\" }\n";
        assert_eq!(
            fence_refusal(refused).as_deref(),
            Some("workroom-fence: refused: \"x\" is a link; nothing was started")
        );
        let ran = "{ \"child-pid\": 4242 }\n{ \"exit-code\": 70 }\n";
        assert_eq!(fence_refusal(ran), None);
        assert_eq!(recorded_exit(ran), Some(70));
        assert_eq!(recorded_exit("{ \"child-pid\": 4242 }\n"), None);
        assert_eq!(recorded_exit(""), None);
        assert_eq!(recorded_exit("{\"exit-code\":0}"), Some(0));
        assert_eq!(json_string("\"a\\u0041\\n\"", 0).as_deref(), Some("aA\n"));
        assert_eq!(json_string("\"not closed", 0), None);
    }
}
