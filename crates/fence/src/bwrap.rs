//! The bubblewrap backend: the hardened process fence. What it is made of:
//!
//! - `--unshare-all`, `--die-with-parent`, `--new-session`, `--cap-drop ALL`, `--clearenv`
//! - `--seccomp`: a list of the system calls the fenced program may make, with every other one refused, and no 32-bit
//!   program (`seccomp`: Docker's default list, and what differs from it)
//! - an empty root (`--tmpfs /`), `/proc`, `/dev`, `/tmp` and `/var/tmp` (1777), a home at `/tmp/home` (0700)
//! - `/tmp` and `/var/tmp` on the disk when the request names a scratch folder (`scratch`); the home stays in memory
//!   there, unless the request says it may go to the disk too and nothing it hands the program can hold a secret
//!   ([`Spec::gets_a_secret`])
//! - `/usr` read-only with the merged-`/usr` links; `/usr/local/bin` holding only `node` and what the request shows
//!   there by a name in it; `/usr/bin/gh` masked
//! - a minimal `/etc`: the loader cache and four files handed over as descriptors (passwd, group, nsswitch, hosts)
//! - the network reachable only through `relay.sock`, bound at `/run/workroom/relay.sock` by a relative name (the
//!   launcher's working directory is the socket's folder, which keeps clear of the 108-byte socket path limit)
//! - the work copy writable at its own path, or read-only there when the request says so (`work_read_only`);
//!   or at [`SANDBOX_WORK`], the same place in every fence, when the request says so (`work_same_place`);
//!   optionally a login folder writable at its own path
//! - optionally a `socat` bridge inside the fence (127.0.0.1:8080 to the relay socket; with `workroom_port`,
//!   127.0.0.1:8081 too, for Workroom's own tools) and a `systemd-run --user --scope` wrapper with memory and task
//!   limits
//!
//! And the rules it keeps to:
//!
//! - the two programs are named by absolute path (`/usr/bin/bwrap`, `/usr/bin/systemd-run`), never found through
//!   `PATH`; another bubblewrap is named in the request, never by the environment
//! - where the bubblewrap in use has `--bind-fd`, the work copy and the login folder are opened once, checked
//!   through the open handle, and bound by that handle, so a folder swapped after the check cannot be mounted
//! - no fence starts without that list: a machine it cannot be made for, or a bubblewrap that cannot take it, is a
//!   refusal, and bubblewrap itself ends before the program when the kernel does not take it
//! - the fenced program cannot make a user namespace of its own: the list refuses it with every bubblewrap, and
//!   `--disable-userns` once more where the one in use has it. There are two exceptions, each named in the request, and
//!   each opens only the calls a sandbox is made with (`seccomp::Opening`); the rest of the list, and everything else,
//!   stays as it is:
//!   - `nested`: a project's check that the person let make sandboxes of its own, such as tests that start bubblewrap
//!     or a browser's own sandbox. Such a fence has no way to the network
//!   - `claude_commands`: Claude Code, which puts each command it runs in a sandbox of its own. It has a way to the
//!     network (its model's), so it is refused unless the managed settings that hold Claude Code to that sandbox are
//!     shown in the fence ([`CLAUDE_SETTINGS_DIR`])
//! - when a status file is given, bubblewrap records the start and the end of the fenced program in it
//!
//! It refuses a work copy and a login folder inside one another, a
//! read-only bind that starts or lands inside either (the agent can write there, and bubblewrap follows links it
//! finds on the way), a relay socket name that is not a plain file name, a relay socket that is not a socket.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use crate::env::{carries_credential, secret_name};
use crate::seccomp::{self, Opening};
use crate::{scratch, sys};

pub const LABEL: &str = "process fence (bubblewrap)";
pub const DEFAULT_BWRAP: &str = "/usr/bin/bwrap";
pub const SYSTEMD_RUN: &str = "/usr/bin/systemd-run";
pub const SANDBOX_EGRESS_SOCK: &str = "/run/workroom/relay.sock";
pub const SANDBOX_PROXY_URL: &str = "http://127.0.0.1:8080";
/// The bridge's second port, to the same relay socket. Workroom's own tools are reached on it
/// (`proxy::LOCAL_PATH`), so that a connection to them is never one a program also uses for its model server on
/// the first port: a connection joined to a model server is not read again by the proxy. It is listened on only
/// when the request asks for it ([`Spec::workroom_port`]): a session with Workroom's tools has the port taken, and
/// a program of its own cannot listen there.
pub const SANDBOX_WORKROOM_URL: &str = "http://127.0.0.1:8081";
pub const SANDBOX_HOME: &str = "/tmp/home";
/// Where the work copy is shown when the request asks for the same place in every fence ([`Spec::work_same_place`]).
pub const SANDBOX_WORK: &str = "/workroom/work";
/// What a refusal calls a further work copy.
const MORE_WORK: &str = "more_work";
/// Where the further work copies are in such a fence, each under its own name: beside the work copy, as on this machine.
pub const SANDBOX_MORE_WORK: &str = "/workroom/more";
/// Where a session shows its agent's sign-in, read-only (`agent::entry::FENCED_LOGIN_DIR`).
pub const SIGN_IN_DIR: &str = "/run/workroom-login";
/// Where Claude Code reads managed settings from, which no settings file an agent can write outranks. Workroom's say
/// that every command runs in Claude Code's own sandbox and can make none itself (`agent::wall`). A fence that asks
/// for [`Spec::claude_commands`] must show a folder there.
pub const CLAUDE_SETTINGS_DIR: &str = "/etc/claude-code";
pub const DEFAULT_MEMORY_MAX: &str = "512M";
pub const DEFAULT_TASKS_MAX: u32 = 128;
/// The port a Node runtime's debugger opens on `127.0.0.1` when the process is sent `SIGUSR1`; the inspector's one
/// fixed port, with no fallback. [`Spec::hold_inspector`] holds it so the inspector cannot open there.
pub const INSPECTOR_PORT: u16 = 9229;
/// The `workroom` subcommand that holds [`INSPECTOR_PORT`] and then becomes the fenced program: run as
/// `<workroom> HOLD_PORTS -- <program> <args>` (see [`Spec::hold_inspector`] and `sys::hold_port`).
pub const HOLD_PORTS: &str = "hold-ports";

/// The bubblewrap options the profile cannot be built without. A bubblewrap whose help does not list one of them
/// is refused with the names of the missing ones.
pub const NEEDED: [&str; 18] = [
    "--unshare-all",
    "--die-with-parent",
    "--new-session",
    "--cap-drop",
    "--tmpfs",
    "--proc",
    "--dev",
    "--dir",
    "--chmod",
    "--ro-bind",
    "--symlink",
    "--remount-ro",
    "--ro-bind-data",
    "--bind",
    "--chdir",
    "--clearenv",
    "--setenv",
    "--seccomp",
];

/// The script the fenced command is wrapped in when the bridge is on: it starts `socat` from the fence's loopback
/// port 8080 to the relay socket, waits until it answers (at most a second), then runs the command. A bridge that
/// does not come up (`socat` ended, or the port never answered) ends the run with exit 70 and says why on stderr,
/// rather than starting the command with no way out to the places it is allowed.
const SOCAT_WRAPPER: &str = "socat TCP-LISTEN:8080,bind=127.0.0.1,fork,reuseaddr UNIX-CONNECT:/run/workroom/relay.sock </dev/null >/dev/null 2>&1 &\n\
bridge=$!\n\
i=0\n\
until socat -u OPEN:/dev/null TCP:127.0.0.1:8080 2>/dev/null; do\n\
  if ! kill -0 \"$bridge\" 2>/dev/null; then\n\
    code=0; wait \"$bridge\" || code=$?\n\
    echo \"workroom-fence: the network bridge did not start (socat ended with $code)\" >&2\n\
    exit 70\n\
  fi\n\
  i=$((i + 1))\n\
  if [ \"$i\" -ge 50 ]; then\n\
    echo \"workroom-fence: the network bridge did not answer on 127.0.0.1:8080 within a second\" >&2\n\
    kill \"$bridge\" 2>/dev/null\n\
    exit 70\n\
  fi\n\
  sleep 0.02\n\
done\n\
exec \"$@\"\n";

/// The same with the second port ([`SANDBOX_WORKROOM_URL`], 8081, for Workroom's own tools) to the same relay
/// socket: it waits until both answer. Both lead to the same proxy: the second port reaches nothing the first does
/// not.
const SOCAT_WRAPPER_WORKROOM: &str = "socat TCP-LISTEN:8080,bind=127.0.0.1,fork,reuseaddr UNIX-CONNECT:/run/workroom/relay.sock </dev/null >/dev/null 2>&1 &\n\
bridge=$!\n\
socat TCP-LISTEN:8081,bind=127.0.0.1,fork,reuseaddr UNIX-CONNECT:/run/workroom/relay.sock </dev/null >/dev/null 2>&1 &\n\
second=$!\n\
i=0\n\
until socat -u OPEN:/dev/null TCP:127.0.0.1:8080 2>/dev/null && socat -u OPEN:/dev/null TCP:127.0.0.1:8081 2>/dev/null; do\n\
  for pid in \"$bridge\" \"$second\"; do\n\
    if ! kill -0 \"$pid\" 2>/dev/null; then\n\
      code=0; wait \"$pid\" || code=$?\n\
      echo \"workroom-fence: the network bridge did not start (socat ended with $code)\" >&2\n\
      kill \"$bridge\" \"$second\" 2>/dev/null\n\
      exit 70\n\
    fi\n\
  done\n\
  i=$((i + 1))\n\
  if [ \"$i\" -ge 50 ]; then\n\
    echo \"workroom-fence: the network bridge did not answer on 127.0.0.1:8080 and 8081 within a second\" >&2\n\
    kill \"$bridge\" \"$second\" 2>/dev/null\n\
    exit 70\n\
  fi\n\
  sleep 0.02\n\
done\n\
exec \"$@\"\n";

/// Put before the last line of either wrapper when the request asks for it ([`Spec::say_bridge`]): before the command
/// begins, the script says on the relay socket which processes the bridge is, and waits for a yes. The proxy there
/// learns so which process the command is, and lets nothing else of the fence have a tunnel
/// (`crates/proxy/src/opener.rs`). Without a yes the command is not run.
const SAY_BRIDGE: &str = "said=$(printf 'WORKROOM-BRIDGE %s %s\\r\\n\\r\\n' \"$bridge\" \"${second:-0}\" | \
socat -t 10 - UNIX-CONNECT:/run/workroom/relay.sock 2>/dev/null)\n\
case \"$said\" in\n\
  'HTTP/1.1 200 '*) ;;\n\
  *)\n\
    echo \"workroom-fence: the agent program was not started: Workroom could not tell its processes apart, so it could not hold its network to it alone (${said##*workroom: })\" >&2\n\
    kill \"$bridge\" ${second:+\"$second\"} 2>/dev/null\n\
    exit 70 ;;\n\
esac\n";

/// The script a fenced command is wrapped in when the bridge is on.
fn bridge_wrapper(second_port: bool, say: bool) -> String {
    let wrapper = if second_port {
        SOCAT_WRAPPER_WORKROOM
    } else {
        SOCAT_WRAPPER
    };
    if !say {
        return wrapper.to_string();
    }
    let start = "exec \"$@\"\n";
    let before = wrapper.strip_suffix(start).unwrap_or(wrapper);
    format!("{before}{SAY_BRIDGE}{start}")
}

/// Why a fence could not be described or started.
#[derive(Debug)]
pub enum Error {
    /// What was asked for is not allowed or not possible; the text says what and why.
    Refused(String),
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Refused(why) => write!(f, "{why}"),
            Error::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

fn refused<T>(why: String) -> Result<T, Error> {
    Err(Error::Refused(why))
}

/// The numbers of the four descriptors that carry the fence's `/etc` files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EtcNumbers {
    pub users: i32,
    pub group: i32,
    pub nsswitch: i32,
    pub hosts: i32,
}

/// Four pipes, each holding one small `/etc` file for the fence. They stay open across exec; dropping this closes
/// them.
#[derive(Debug)]
pub struct EtcFds {
    users: OwnedFd,
    group: OwnedFd,
    nsswitch: OwnedFd,
    hosts: OwnedFd,
}

impl EtcFds {
    pub fn numbers(&self) -> EtcNumbers {
        EtcNumbers {
            users: self.users.as_raw_fd(),
            group: self.group.as_raw_fd(),
            nsswitch: self.nsswitch.as_raw_fd(),
            hosts: self.hosts.as_raw_fd(),
        }
    }
}

/// The text of the four files, for a user and group id.
pub fn etc_texts(uid: u32, gid: u32) -> [String; 4] {
    [
        format!("agent:x:{uid}:{gid}::{SANDBOX_HOME}:/bin/sh\n"),
        format!("agent:x:{gid}:\n"),
        "passwd: files\ngroup: files\nhosts: files\n".to_string(), // leak-gate: allow nsswitch.conf text
        "127.0.0.1 localhost\n::1 localhost\n".to_string(),
    ]
}

/// Make the four pipes for this process's own user and group. See [`sys::data_pipe`] for when this may be called.
pub fn make_etc_fds() -> io::Result<EtcFds> {
    let [users, group, nsswitch, hosts] = etc_texts(sys::uid(), sys::gid());
    Ok(EtcFds {
        users: sys::data_pipe(users.as_bytes())?,
        group: sys::data_pipe(group.as_bytes())?,
        nsswitch: sys::data_pipe(nsswitch.as_bytes())?,
        hosts: sys::data_pipe(hosts.as_bytes())?,
    })
}

/// What the bubblewrap in use offers beyond the options the profile needs, read from its own help text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Caps {
    /// `--bind-fd`: bind a folder by an open handle (bubblewrap 0.10.0 and 0.6.3; some distributors backport it).
    pub bind_fd: bool,
    /// `--disable-userns`: the fenced program cannot make user namespaces (bubblewrap 0.8.0 and later).
    pub disable_userns: bool,
    /// `--json-status-fd`: bubblewrap records the start and the exit code of the fenced program.
    pub json_status_fd: bool,
}

/// Is `option` one of the options a bubblewrap help text lists (the first word of a line)?
fn listed(help: &str, option: &str) -> bool {
    help.lines()
        .any(|line| line.split_whitespace().next() == Some(option))
}

impl Caps {
    /// From a help text. `Err` names the needed options the text does not list.
    pub fn from_help(help: &str) -> Result<Caps, Vec<&'static str>> {
        let missing: Vec<&'static str> = NEEDED
            .iter()
            .copied()
            .filter(|o| !listed(help, o))
            .collect();
        if !missing.is_empty() {
            return Err(missing);
        }
        Ok(Caps {
            bind_fd: listed(help, "--bind-fd"),
            disable_userns: listed(help, "--disable-userns"),
            json_status_fd: listed(help, "--json-status-fd"),
        })
    }

    /// Ask the program at `bwrap`. A program that cannot be run, or that does not offer what the profile needs,
    /// is a refusal: there is no fence without it, and nothing is started in its place. Asking means running
    /// the program on this machine, outside any fence, so the caller says which folders a fenced program can
    /// write (`writable`; none for a caller that has no session), and a program inside one, or one not named
    /// by its real path, is refused unrun ([`check_program_place`]). The rule is here, in the function every
    /// caller goes through before the named bubblewrap is run for anything, so that no caller can leave the
    /// rule out; what a caller can still get wrong is the list of folders it passes.
    pub fn read(bwrap: &Path, writable: &[&Path]) -> Result<Caps, Error> {
        let shown = bwrap.display();
        // A bare name would be looked for on PATH. The program asked is the one named, or none is.
        if !bwrap.is_absolute() {
            return refused(format!(
                "the bubblewrap to run must be named by an absolute path: {bwrap:?}"
            ));
        }
        check_bwrap_place(bwrap, writable)?;
        let out = match Command::new(bwrap)
            .arg("--help")
            .env_clear()
            .stdin(Stdio::null())
            .output()
        {
            Ok(out) => out,
            Err(e) => {
                return refused(format!(
                    "{shown} cannot be run ({e}): the process fence is not available here"
                ))
            }
        };
        let mut help = String::from_utf8_lossy(&out.stdout).into_owned();
        help.push_str(&String::from_utf8_lossy(&out.stderr));
        Caps::from_help(&help).or_else(|missing| {
            refused(format!(
                "{shown} does not offer {}: the fence cannot be built with it",
                missing.join(", ")
            ))
        })
    }

    /// From a list such as `bind-fd,json-status-fd` (empty for none). For `workroom-fence argv`, which prints a list
    /// without asking any program.
    pub fn from_names(list: &str) -> Result<Caps, Error> {
        let mut caps = Caps::default();
        for name in list.split(',').filter(|n| !n.is_empty()) {
            match name {
                "bind-fd" => caps.bind_fd = true,
                "disable-userns" => caps.disable_userns = true,
                "json-status-fd" => caps.json_status_fd = true,
                other => return refused(format!("unknown bubblewrap ability {other:?}")),
            }
        }
        Ok(caps)
    }
}

/// The first line `bwrap --version` prints, or "version not known". Not for a caller outside this file: it
/// runs the named program under no rule, and [`describe`] calls it only for a program [`Caps::read`] has just
/// passed.
fn version(bwrap: &Path) -> String {
    Command::new(bwrap)
        .arg("--version")
        .env_clear()
        .stdin(Stdio::null())
        .output()
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .next()
                .map(str::to_string)
        })
        .filter(|l| !l.is_empty())
        .unwrap_or_else(|| "version not known".to_string())
}

/// Whether the fenced program is kept from making user namespaces, and why not where it is not.
fn namespaces_line(caps: &Caps, spec: Option<&Spec>) -> String {
    let (kept, why) = if spec.is_some_and(|s| s.claude_commands) {
        (
            "no",
            " (left out for Claude Code alone, which puts each command it runs in a sandbox of its own; whether those \
             commands can make any is up to the settings shown at /etc/claude-code)",
        )
    } else if spec.is_some_and(|s| s.nested) {
        (
            "no",
            " (this project's check may start sandboxes of its own; it has no network)",
        )
    } else if !caps.disable_userns {
        (
            "yes",
            " (by the list of refused system calls; this bubblewrap has no switch for it, 0.8.0 and later do)",
        )
    } else {
        ("yes", "")
    };
    format!("the fenced program is kept from making user namespaces of its own: {kept}{why}")
}

/// What this fence is on this machine, for a person: the label the page shows, and under it what holds and what
/// does not, each in plain words. The report runs the named bubblewrap twice (to ask what it offers, and for
/// its version), so `writable` is as for [`Caps::read`]: the folders a fenced program can write, or none for a
/// caller that has no session. The version is asked only of a program `read` has just passed. `spec` is the request
/// the report is about, for what it leaves out of a fence; `None` reports a fence with nothing left out.
pub fn describe(
    bwrap: &Path,
    writable: &[&Path],
    spec: Option<&Spec>,
) -> Result<Vec<String>, Error> {
    let caps = Caps::read(bwrap, writable)?;
    let yes_no = |b: bool| if b { "yes" } else { "no" };
    Ok(vec![
        LABEL.to_string(),
        format!("program: {} ({})", bwrap.display(), version(bwrap)),
        "the fenced program sees its work copy (writable), /usr and the loader's cache /etc/ld.so.cache \
         (read-only), an empty home, and an empty /tmp and /var/tmp; of the rest of this machine it sees only what its session adds and \
         names (a login folder, read-only binds, a node program); it has no network except the relay socket \
         when one is given"
            .to_string(),
        format!(
            "folders are bound by an open handle, so a folder swapped after the check cannot be mounted: {}{}",
            yes_no(caps.bind_fd),
            if caps.bind_fd {
                ""
            } else {
                " (this bubblewrap has no --bind-fd; folders are checked, then bound by path)"
            }
        ),
        format!(
            "rarely used system calls are refused ({}), and 32-bit programs are ended at their first call \
             (\"Bad system call\")",
            seccomp::BASE
        ),
        namespaces_line(&caps, spec),
        format!(
            "the start and the exit code of the fenced program are recorded when a status file is given: {}",
            yes_no(caps.json_status_fd)
        ),
    ])
}

/// The descriptor numbers an argument list refers to. They must be open, and stay open across exec, in the
/// process that runs the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fds {
    pub etc: EtcNumbers,
    /// The list of system calls ([`seccomp::filter_bytes`]).
    pub seccomp: i32,
    /// The work copy's handle; needed when the bubblewrap in use binds by handle.
    pub work: Option<i32>,
    /// The handles of the further work copies, in the order the request names them; needed likewise.
    pub more_work: Vec<i32>,
    /// The login folder's handle; needed likewise when there is a login folder.
    pub login: Option<i32>,
    /// Where bubblewrap writes its status records, if anywhere.
    pub status: Option<i32>,
}

impl Fds {
    /// Every number in here: the descriptors that must stay open across the exec, and no others.
    pub fn all(&self) -> Vec<i32> {
        [
            Some(self.etc.users),
            Some(self.etc.group),
            Some(self.etc.nsswitch),
            Some(self.etc.hosts),
            Some(self.seccomp),
            self.work,
            self.login,
            self.status,
        ]
        .into_iter()
        .flatten()
        .chain(self.more_work.iter().copied())
        .collect()
    }
}

/// Everything `workroom-fence run` holds open for the launcher: the four `/etc` pipes, the list of system calls and,
/// where the bubblewrap in use binds by handle, the checked folders. Dropping this closes them.
#[derive(Debug)]
pub struct Held {
    etc: EtcFds,
    seccomp: OwnedFd,
    work: Option<OwnedFd>,
    more_work: Vec<OwnedFd>,
    login: Option<OwnedFd>,
}

impl Held {
    pub fn numbers(&self, status: Option<i32>) -> Fds {
        Fds {
            etc: self.etc.numbers(),
            seccomp: self.seccomp.as_raw_fd(),
            work: self.work.as_ref().map(AsRawFd::as_raw_fd),
            more_work: self.more_work.iter().map(AsRawFd::as_raw_fd).collect(),
            login: self.login.as_ref().map(AsRawFd::as_raw_fd),
            status,
        }
    }
}

/// The folder at `path`, checked as [`validate_real_dir`] checks it, then opened with no link followed and
/// checked again through the open handle (still a folder, still this user's). The handle stays open across exec.
fn open_checked_dir(path: &Path, label: &str) -> Result<OwnedFd, Error> {
    let real = validate_real_dir(path, label)?;
    let shown = real.display();
    let fd = match sys::open_dir_no_links(&real) {
        Ok(fd) => fd,
        Err(e) if sys::is_link_refusal(&e) => {
            return refused(format!(
                "{label} has a link in its path, which is not followed: {shown}"
            ))
        }
        Err(e) => return refused(format!("{label} cannot be opened ({shown}): {e}")),
    };
    let file = std::fs::File::from(fd);
    let meta = file.metadata()?;
    let uid = sys::uid();
    if !meta.is_dir() || meta.uid() != uid {
        return refused(format!(
            "{label} changed while it was being checked (now owned by uid {}, a folder: {}): {shown}",
            meta.uid(),
            meta.is_dir()
        ));
    }
    let fd = OwnedFd::from(file);
    sys::keep_across_exec(&fd)?;
    Ok(fd)
}

/// Make the pipes and open the folders for `spec`, and look at the node program it names. A list of system calls that
/// cannot be made is an error here, before anything starts. See
/// [`sys::data_pipe`] for when this may be called.
pub fn hold(spec: &Spec, caps: &Caps) -> Result<Held, Error> {
    if let Some(node) = &spec.node_bin {
        check_node(node)?;
    }
    let (work, more_work, login) = if caps.bind_fd {
        (
            Some(open_checked_dir(&spec.work_copy, "work_copy")?),
            (spec.more_work.iter())
                .map(|dir| open_checked_dir(dir, MORE_WORK))
                .collect::<Result<_, _>>()?,
            match &spec.login_dir {
                Some(dir) => Some(open_checked_dir(dir, "login_dir")?),
                None => None,
            },
        )
    } else {
        (None, Vec::new(), None)
    };
    Ok(Held {
        etc: make_etc_fds()?,
        seccomp: sys::data_pipe(&seccomp::filter_bytes(spec.opening())?)?,
        work,
        more_work,
        login,
    })
}

/// `path` made absolute against the working directory and tidied by its text alone (`.` dropped, `..` taking the
/// part before it), without looking at the file system: what Python's `os.path.abspath` gives.
fn absolute_by_text(path: &Path) -> io::Result<PathBuf> {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let mut out = PathBuf::from("/");
    for part in joined.components() {
        match part {
            Component::RootDir | Component::CurDir | Component::Prefix(_) => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(name) => out.push(name),
        }
    }
    Ok(out)
}

/// Is `path` absolute and its own tidied form: no `.`, no `..`, no doubled or trailing `/`? Such a name is read
/// as the same text from every working directory, by every reader that takes a name by its text.
pub fn is_tidy_absolute(path: &Path) -> bool {
    path.is_absolute()
        && absolute_by_text(path).is_ok_and(|tidy| tidy.as_os_str() == path.as_os_str())
}

/// The folder at `path`, checked: it exists, is a real folder (not a link, and no part of its path is a link) and
/// belongs to this user. Returns its path. `label` names it in the refusal.
pub fn validate_real_dir(path: &Path, label: &str) -> Result<PathBuf, Error> {
    if path.as_os_str().is_empty() {
        return refused(format!("{label} must be a non-empty directory path"));
    }
    let abs = absolute_by_text(path)?;
    let shown = abs.display();
    let meta = match std::fs::symlink_metadata(&abs) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return refused(format!("{label} does not exist: {shown}"))
        }
        Err(e) => return refused(format!("{label} cannot be stat'd ({shown}): {e}")),
    };
    if meta.file_type().is_symlink() {
        return refused(format!("{label} must not be a symlink: {shown}"));
    }
    if !meta.is_dir() {
        return refused(format!("{label} must be a directory: {shown}"));
    }
    let real = std::fs::canonicalize(&abs)?;
    if real != abs {
        return refused(format!(
            "{label} contains symlink path component ({shown} -> {})",
            real.display()
        ));
    }
    let uid = sys::uid();
    if meta.uid() != uid {
        return refused(format!(
            "{label} must be owned by uid {uid} (got {}): {shown}",
            meta.uid()
        ));
    }
    Ok(real)
}

/// The node program a request names, looked at before a fence is started: a plain file that can be run, named
/// by its real path. (A link in the path would be followed again by bubblewrap, later, when it binds the file.)
pub fn check_node(node: &Path) -> Result<(), Error> {
    let shown = node.display();
    let meta = match std::fs::symlink_metadata(node) {
        Ok(meta) => meta,
        Err(e) => {
            return refused(format!(
                "the node program cannot be looked at ({shown}): {e}"
            ))
        }
    };
    if !meta.is_file() || meta.mode() & 0o111 == 0 {
        return refused(format!(
            "the node program is not a plain file that can be run: {shown}"
        ));
    }
    match std::fs::canonicalize(node) {
        Ok(real) if real == node => Ok(()),
        Ok(real) => refused(format!(
            "the node program must be named by its real path, with no link in it: {shown} is {}",
            real.display()
        )),
        Err(e) => refused(format!(
            "the node program cannot be looked at ({shown}): {e}"
        )),
    }
}

/// The `systemd-run --user --scope` wrapper and its limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope {
    /// The unit's name; one is made up when this is `None`.
    pub unit: Option<String>,
    pub memory_max: String,
    pub tasks_max: u32,
    /// More `-p` properties, each as `Name=value`.
    pub extra_props: Vec<String>,
}

impl Scope {
    /// The `systemd-run` command that starts what follows it in this scope.
    pub(crate) fn argv(&self) -> Vec<OsString> {
        let unit = self.unit.clone().unwrap_or_else(|| {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos())
                .unwrap_or(0);
            format!("workroom-fence-{}-{nanos:09}.scope", std::process::id())
        });
        let mut argv: Vec<OsString> = Vec::new();
        push(&mut argv, &[SYSTEMD_RUN, "--user", "--scope", "--quiet"]);
        argv.push(format!("--unit={unit}").into());
        argv.push("-p".into());
        argv.push(format!("MemoryMax={}", self.memory_max).into());
        push(&mut argv, &["-p", "MemorySwapMax=0", "-p"]);
        argv.push(format!("TasksMax={}", self.tasks_max).into());
        for prop in &self.extra_props {
            argv.push("-p".into());
            argv.push(prop.into());
        }
        argv.push("--".into());
        argv
    }
}

impl Default for Scope {
    fn default() -> Self {
        Scope {
            unit: None,
            memory_max: DEFAULT_MEMORY_MAX.to_string(),
            tasks_max: DEFAULT_TASKS_MAX,
            extra_props: Vec::new(),
        }
    }
}

/// What a fence is asked to be.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Spec {
    /// The agent's copy of the work, writable inside the fence at its own path.
    pub work_copy: PathBuf,
    /// The agent's copies of further folders, side by side in one folder that has nothing else to show. Each is held as
    /// the work copy is: writable, or read-only when that is asked for the work copy. The folder they are in is at its
    /// own path or, with `work_same_place`, at [`SANDBOX_MORE_WORK`], and takes no file beside them.
    pub more_work: Vec<PathBuf>,
    /// Show the work copy read-only inside the fence: the fenced program reads it and cannot change, add or
    /// remove a file in it. Every other rule treats the folder as one the program can write, as before.
    pub work_read_only: bool,
    /// Show the work copy at [`SANDBOX_WORK`] and not at its own path. It is the same one folder under another name, and
    /// nothing more is shown: a build tool that writes whole paths into what it builds then finds them right in a copy
    /// of that build which another fence is given.
    pub work_same_place: bool,
    /// A login folder kept for the agent, writable inside the fence at its own path.
    pub login_dir: Option<PathBuf>,
    /// The relay socket; `None` leaves the fence with no way out to the network at all.
    pub relay: Option<Relay>,
    /// More read-only binds, each (source, destination).
    pub extra_ro_binds: Vec<(String, String)>,
    /// Variables set inside the fence after the fixed ones, in name order.
    pub env: BTreeMap<String, String>,
    /// Start the `socat` bridge inside the fence and point `HTTP_PROXY` at it. Needs a relay socket.
    pub socat_bridge: bool,
    /// With the bridge, listen on its second port too ([`SANDBOX_WORKROOM_URL`]), for Workroom's own tools. Only a
    /// session that has them asks: the port is then taken inside the fence. Needs the bridge.
    pub workroom_port: bool,
    /// Before the command begins, say on the relay socket which processes the bridge is, so that the proxy there can
    /// give tunnels to the command's own process alone. The command does not run without its yes. Needs the bridge.
    pub say_bridge: bool,
    /// Leave `--disable-userns` out, and open the calls it takes ([`Opening::NestedCheck`]): the fenced program may make
    /// user namespaces, and so sandboxes, of its own. Only for a project's check whose person asked for it, and refused
    /// together with a relay; an agent's own fence never has it.
    pub nested: bool,
    /// Leave `--disable-userns` out, and open the calls it takes ([`Opening::ClaudeCommands`]), for Claude Code, and for
    /// no other agent: it starts bubblewrap for every command it runs, and without namespaces none of its commands runs.
    /// Refused unless [`CLAUDE_SETTINGS_DIR`] is one of the read-only binds, and refused together with `nested`.
    pub claude_commands: bool,
    /// Wrap the whole thing in a systemd scope with limits.
    pub scope: Option<Scope>,
    /// A `node` program to show inside the fence at `/usr/local/bin/node`: the real, absolute path of a file
    /// outside every folder the fenced program can write. `None` shows none there. It is part of the request
    /// and is never looked for on `PATH`.
    pub node_bin: Option<PathBuf>,
    /// The bubblewrap to run, by absolute path; [`DEFAULT_BWRAP`] when `None`. It is part of the request, where a
    /// record can show it, and is never taken from the environment.
    pub bwrap: Option<PathBuf>,
    /// A file, made by the caller beforehand, that takes one line when `workroom-fence` itself refuses or cannot
    /// start the launcher, and bubblewrap's own records (the start, then the exit code of the fenced program)
    /// where the bubblewrap in use writes them. With it a caller can tell the exit code of the fenced program
    /// from an exit code of the fence. It must be outside every folder the fenced program can write.
    pub status_file: Option<PathBuf>,
    /// The scratch folder made for this one start ([`crate::scratch::make`]): its `tmp` is the fence's `/tmp`, its
    /// `var-tmp` the fence's `/var/tmp`. `None` keeps both in memory.
    pub scratch: Option<PathBuf>,
    /// The home folder may be on the disk with `/tmp`, which it is in. It still stays in memory where
    /// [`Spec::gets_a_secret`] says the program is given something that can hold one.
    pub home_on_disk: bool,
    /// Folders below `/tmp` that stay in memory, empty and this user's alone (0700): where a program is known to put
    /// what must not reach the disk. Only with a scratch folder; without one all of `/tmp` is in memory.
    pub memory_dirs: Vec<String>,
    /// Before the fenced program begins, hold the Node debugger's port on the fence's loopback, so that a Node runtime's
    /// inspector is refused it and the signal-only path a command could use to drive the agent out with its sign-in is
    /// shut. The value is the absolute path, as it is inside the fence, of the `workroom` binary that does the hold: it
    /// is run as `PATH hold-ports -- <program> <args>`, binds [`INSPECTOR_PORT`] on `127.0.0.1`, keeps that socket open
    /// and then becomes the program (`sys::hold_port`, whose doc says what the hold rests on and does not by itself
    /// guarantee). Only for a start with egress, where the door leads somewhere; harmless for a program that is not Node
    /// and for Claude Code, which ends at the signal. `None` holds nothing.
    pub hold_inspector: Option<String>,
}

/// Where the relay's socket is on this machine: a folder the agent cannot reach, and a plain file name in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relay {
    pub dir: PathBuf,
    pub name: String,
}

impl Spec {
    /// The bubblewrap this request names.
    pub fn bwrap_path(&self) -> PathBuf {
        self.bwrap
            .clone()
            .unwrap_or_else(|| PathBuf::from(DEFAULT_BWRAP))
    }

    /// What this request opens beyond the list of system calls: the two exceptions hang on their own options, and
    /// nothing else opens anything.
    pub fn opening(&self) -> Opening {
        if self.claude_commands {
            Opening::ClaudeCommands
        } else if self.nested {
            Opening::NestedCheck
        } else {
            Opening::None
        }
    }

    /// The folders of this machine that this request's fenced program can write: its work copies, its login folder and
    /// its scratch folder.
    pub fn writable(&self) -> Vec<&Path> {
        let mut writable = vec![self.work_copy.as_path()];
        writable.extend(self.more_work.iter().map(PathBuf::as_path));
        writable.extend(self.login_dir.as_deref());
        writable.extend(self.scratch.as_deref());
        writable
    }

    /// Can anything this request hands the program hold a key or a sign-in? Read from the request itself, so that a
    /// caller that begins to hand one over need not remember what follows from it: the program's home then stays in
    /// memory ([`Spec::home_in_memory`]). Any of these is enough:
    /// - a login folder, or a way to the network (over which a program can sign in);
    /// - a variable with the name of a credential, or an address with a password in it;
    /// - a read-only bind that is shown where a sign-in is ([`SIGN_IN_DIR`]), or whose file, or an entry at the top of
    ///   whose folder, has a name that usually means a secret ([`crate::env::secret_name`]).
    ///
    /// What it cannot see: a secret under a plain name, or deeper in a bound folder. Such a file is on the disk already.
    pub fn gets_a_secret(&self) -> bool {
        let named = |path: &Path| {
            path.file_name()
                .is_some_and(|n| secret_name(&n.to_string_lossy()))
        };
        self.login_dir.is_some()
            || self.relay.is_some()
            || self.env.iter().any(|(n, v)| carries_credential(n, v))
            || self.extra_ro_binds.iter().any(|(src, dst)| {
                let (src, dst) = (Path::new(src), Path::new(dst));
                within(dst, Path::new(SIGN_IN_DIR))
                    || named(src)
                    || named(dst)
                    || std::fs::read_dir(src)
                        .is_ok_and(|entries| entries.flatten().any(|e| named(&e.path())))
            })
    }

    /// Is the fenced program's home folder kept in memory?
    pub fn home_in_memory(&self) -> bool {
        self.scratch.is_none() || !self.home_on_disk || self.gets_a_secret()
    }

    /// [`check_bwrap_place`] for this request's bubblewrap and the folders its fenced program can write.
    pub fn check_bwrap_place(&self) -> Result<(), Error> {
        check_bwrap_place(&self.bwrap_path(), &self.writable())
    }

    /// The working directory the launcher must be started in: the relay socket's folder (the socket is named by a
    /// relative path), or the work copy when there is no relay. The folder is given by its name tidied by text,
    /// which is the folder the layout rules judged ([`validate_real_dir`]). As the caller wrote it, the name
    /// could lead the kernel to another folder, and the relay's socket would be looked for there.
    pub fn launch_dir(&self) -> io::Result<PathBuf> {
        let named = match &self.relay {
            Some(relay) => &relay.dir,
            None => &self.work_copy,
        };
        absolute_by_text(named)
    }

    /// This request as the options of `workroom-fence run`: what that command reads back into the same request.
    pub fn to_options(&self) -> Vec<OsString> {
        let mut out: Vec<OsString> = Vec::new();
        let mut add =
            |items: &[&std::ffi::OsStr]| out.extend(items.iter().map(|i| i.to_os_string()));
        add(&["--work-copy".as_ref(), self.work_copy.as_os_str()]);
        for more in &self.more_work {
            add(&["--more-work".as_ref(), more.as_os_str()]);
        }
        if self.work_read_only {
            add(&["--work-read-only".as_ref()]);
        }
        if self.work_same_place {
            add(&["--work-same-place".as_ref()]);
        }
        if let Some(login) = &self.login_dir {
            add(&["--login-dir".as_ref(), login.as_os_str()]);
        }
        if let Some(relay) = &self.relay {
            add(&["--sock-dir".as_ref(), relay.dir.as_os_str()]);
            add(&["--relay-sock-name".as_ref(), relay.name.as_ref()]);
        }
        for (source, destination) in &self.extra_ro_binds {
            add(&["--ro-bind".as_ref(), source.as_ref(), destination.as_ref()]);
        }
        for (name, value) in &self.env {
            add(&["--setenv".as_ref(), name.as_ref(), value.as_ref()]);
        }
        if self.socat_bridge {
            add(&["--socat-bridge".as_ref()]);
        }
        if self.workroom_port {
            add(&["--workroom-port".as_ref()]);
        }
        if self.say_bridge {
            add(&["--say-bridge".as_ref()]);
        }
        if self.nested {
            add(&["--nested".as_ref()]);
        }
        if self.claude_commands {
            add(&["--claude-commands".as_ref()]);
        }
        if let Some(node) = &self.node_bin {
            add(&["--node-bin".as_ref(), node.as_os_str()]);
        }
        if let Some(bwrap) = &self.bwrap {
            add(&["--bwrap".as_ref(), bwrap.as_os_str()]);
        }
        if let Some(status) = &self.status_file {
            add(&["--status-file".as_ref(), status.as_os_str()]);
        }
        if let Some(scratch) = &self.scratch {
            add(&["--scratch".as_ref(), scratch.as_os_str()]);
        }
        if self.home_on_disk {
            add(&["--home-on-disk".as_ref()]);
        }
        for dir in &self.memory_dirs {
            add(&["--memory-dir".as_ref(), dir.as_ref()]);
        }
        if let Some(holder) = &self.hold_inspector {
            add(&["--hold-inspector".as_ref(), holder.as_ref()]);
        }
        if let Some(scope) = &self.scope {
            add(&["--scope".as_ref()]);
            if let Some(unit) = &scope.unit {
                add(&["--scope-unit".as_ref(), unit.as_ref()]);
            }
            add(&["--memory-max".as_ref(), scope.memory_max.as_ref()]);
            add(&["--tasks-max".as_ref(), scope.tasks_max.to_string().as_ref()]);
            for prop in &scope.extra_props {
                add(&["--scope-prop".as_ref(), prop.as_ref()]);
            }
        }
        out
    }
}

/// The checked places of a request.
struct Layout {
    work: PathBuf,
    /// The folder with the further work copies, and each of them.
    more_work: Option<(PathBuf, Vec<PathBuf>)>,
    login: Option<PathBuf>,
    scratch: Option<PathBuf>,
}

/// Is `inner` the folder `outer` or somewhere inside it? Both are tidy absolute paths.
fn within(inner: &Path, outer: &Path) -> bool {
    inner.starts_with(outer)
}

/// A program that is run on this machine, outside any fence, must not be a file a fenced program could have
/// written, now or by the time it is run. Three tests:
/// - by the text of its path it does not lie inside any of the `writable` folders (this also covers a file that
///   is not there yet), and where its path really leads does not lie inside one either (a link elsewhere that
///   points in);
/// - it is there. A program that is not there is refused here and no run of it is tried, so nothing a fenced
///   program makes at that name afterwards is run in its place;
/// - its path is its real path, with no link in it. The program is run by its path after this check, and more
///   than once (to be asked, to build the fence, for every command of a session). A link on the way could lead
///   through a folder a fenced program can write and be changed there between the check and a run. A path
///   without links that lies outside those folders has nothing on it that a fenced program can change.
///
/// Each of the `writable` folders is judged by its name tidied by text, as [`validate_real_dir`] tidies it: that
/// is the folder the fence goes on to use. As a caller wrote it, a name can lead the kernel somewhere else, or
/// nowhere (`/a/missing/../work` does not resolve while `/a/missing` is not there, and is `/a/work` to the
/// fence), and a test against the name as written lets a program inside the fence's folder through. A
/// program that passes is named by its real path, and a folder the fence takes is too, so for a request that
/// `workroom-fence run` takes on to a fence the test by text against the tidied name is exact. That holds for one
/// reader in one working directory. A session names its folders to this rule and again to `workroom-fence run`,
/// which it starts elsewhere, so it takes only names that read the same from everywhere
/// ([`is_tidy_absolute`]).
///
/// A name can have a second reading: with a link before a `..`, the name as written leads the kernel to another
/// folder than its tidied text names. The fence does not use that folder. A program inside it is refused all
/// the same, in words of its own: a caller that names a folder in a way that reads two ways gets no program
/// from either. That
/// refusal has a cost. Where the second reading leads can be the fenced program's choice: when the part before
/// the `..` lies in a folder it can write, it can put a link there, and the next command under that name is
/// refused (a work copy named `W/sub/..` with `W/sub` made a link, say). It fails closed, it needs a caller that spells a folder so, and it cannot reach a session,
/// whose names are tidy.
///
/// What this does not see: a second name outside those folders for a file inside one (a hard link), or a
/// second place where such a folder is mounted. Only the caller could have made either.
pub fn check_program_place(what: &str, program: &Path, writable: &[&Path]) -> Result<(), Error> {
    let shown = program.display();
    let real = std::fs::canonicalize(program);
    for named in writable {
        let folder = absolute_by_text(named)?;
        let leads_into = |folder: &Path| matches!((&real, std::fs::canonicalize(folder)), (Ok(r), Ok(f)) if within(r, &f));
        let by_text = within(program, &folder);
        let by_link = leads_into(&folder);
        let by_other_reading = leads_into(named);
        if by_other_reading && !by_text && !by_link {
            return refused(format!(
                "{what} lies where the name {} leads as it is written, and that name is given for a folder the \
                 fenced program can write: {shown}",
                named.display()
            ));
        }
        let agent_can_write_it = by_text || by_link;
        if agent_can_write_it {
            return refused(format!(
                "{what} lies inside {}, where the fenced program can write: {shown}",
                folder.display()
            ));
        }
    }
    let real = match real {
        Ok(real) => real,
        Err(e) => return refused(format!("{what} cannot be run: {shown} ({e})")),
    };
    if real != program {
        return refused(format!(
            "{what} must be named by its real path, with no link in it: {shown} is {}",
            real.display()
        ));
    }
    Ok(())
}

/// [`check_program_place`] for the bubblewrap a request names: it is run to be asked what it offers
/// ([`Caps::read`]) and then to build the fence.
pub fn check_bwrap_place(bwrap: &Path, writable: &[&Path]) -> Result<(), Error> {
    check_program_place("the bubblewrap to run", bwrap, writable)
}

/// The rules on where things are, beyond each folder being real and this user's. Bubblewrap follows links it
/// finds while it sets a fence up, so nothing may be
/// bound from or onto a place a fenced program can write: its work copies and its login folder.
fn check_layout(spec: &Spec) -> Result<Layout, Error> {
    let work = validate_real_dir(&spec.work_copy, "work_copy")?;
    let login = match &spec.login_dir {
        Some(dir) => Some(validate_real_dir(dir, "login_dir")?),
        None => None,
    };
    let more_work = check_more_work(spec)?;
    let shown: Vec<(&str, &Path)> = std::iter::once(("work_copy", work.as_path()))
        .chain(login.iter().map(|l| ("login_dir", l.as_path())))
        .chain((more_work.iter()).map(|(folder, _)| (MORE_WORK, folder.as_path())))
        .collect();
    for (at, (name, folder)) in shown.iter().enumerate() {
        for (other_name, other) in &shown[at + 1..] {
            if within(other, folder) || within(folder, other) {
                return refused(format!(
                    "{name} and {other_name} must not be inside one another: {} and {}",
                    folder.display(),
                    other.display()
                ));
            }
        }
    }
    let scratch = check_scratch(spec, &shown)?;
    let writable: Vec<(&str, &Path)> = shown
        .into_iter()
        .chain(scratch.iter().map(|s| ("the scratch folder", s.as_path())))
        .collect();
    for (src, dst) in &spec.extra_ro_binds {
        for (what, text) in [("source", src), ("destination", dst)] {
            let path = Path::new(text);
            if !path.is_absolute() || absolute_by_text(path)?.as_os_str() != path.as_os_str() {
                return refused(format!(
                    "a read-only bind's {what} must be an absolute path with no `.`, `..` or doubled `/`: {text:?}"
                ));
            }
            for (name, folder) in &writable {
                if within(path, folder) {
                    return refused(format!(
                        "a read-only bind's {what} must not be inside {name}, where the fenced program can write: {text:?}"
                    ));
                }
            }
        }
        if spec.work_same_place {
            let dst = Path::new(dst);
            let more = more_work.as_ref().map(|_| SANDBOX_MORE_WORK);
            for place in std::iter::once(SANDBOX_WORK).chain(more).map(Path::new) {
                if within(dst, place) || within(place, dst) {
                    return refused(format!(
                        "a read-only bind must not land on, in or above the place the work copy is shown at: {dst:?}"
                    ));
                }
            }
        }
        for (name, folder) in &writable {
            if within(folder, Path::new(dst)) {
                return refused(format!(
                    "a read-only bind must not land on or above {name}, which it would cover: {dst:?}"
                ));
            }
        }
    }
    spec.check_bwrap_place()?;
    if let Some(node) = &spec.node_bin {
        if !node.is_absolute() || absolute_by_text(node)?.as_os_str() != node.as_os_str() {
            return refused(format!(
                "the node program must be named by an absolute path with no `.`, `..` or doubled `/`: {node:?}"
            ));
        }
        for (name, folder) in &writable {
            if within(node, folder) {
                return refused(format!(
                    "the node program must not be inside {name}, where the fenced program can write: {node:?}"
                ));
            }
        }
    }
    if let Some(status) = &spec.status_file {
        if !status.is_absolute() || absolute_by_text(status)?.as_os_str() != status.as_os_str() {
            return refused(format!(
                "the status file must be named by an absolute path with no `.`, `..` or doubled `/`: {status:?}"
            ));
        }
        for (name, folder) in &writable {
            if within(status, folder) {
                return refused(format!(
                    "the status file must not be inside {name}, where the fenced program can write: {status:?}"
                ));
            }
        }
    }
    if let Some(relay) = &spec.relay {
        if relay.name.is_empty()
            || relay.name == "."
            || relay.name == ".."
            || relay.name.contains('/')
        {
            return refused(format!(
                "the relay socket's name must be a plain file name: {:?}",
                relay.name
            ));
        }
        let dir = validate_real_dir(&relay.dir, "sock_dir")?;
        for (name, folder) in &writable {
            if within(&dir, folder) || within(folder, &dir) {
                return refused(format!(
                    "sock_dir and {name} must not be inside one another: {} and {}",
                    dir.display(),
                    folder.display()
                ));
            }
        }
        let sock = dir.join(&relay.name);
        match std::fs::symlink_metadata(&sock) {
            Ok(meta) if meta.file_type().is_socket() => {}
            Ok(_) => {
                return refused(format!(
                    "the relay socket is not a socket: {}",
                    sock.display()
                ))
            }
            Err(e) => {
                return refused(format!(
                    "the relay socket is not there ({}): {e}",
                    sock.display()
                ))
            }
        }
    }
    Ok(Layout {
        work,
        more_work,
        login,
        scratch,
    })
}

/// The request's further work copies, checked, and the one folder they all lie right in.
fn check_more_work(spec: &Spec) -> Result<Option<(PathBuf, Vec<PathBuf>)>, Error> {
    let copies = (spec.more_work.iter())
        .map(|dir| validate_real_dir(dir, MORE_WORK))
        .collect::<Result<Vec<_>, _>>()?;
    let Some(first) = copies.first() else {
        return Ok(None);
    };
    let Some(folder) = first.parent() else {
        return refused(
            "a further work copy must be a folder in another one, and `/` is in none".into(),
        );
    };
    for (at, copy) in copies.iter().enumerate() {
        if copy.parent() != Some(folder) || copies[..at].contains(copy) {
            return refused(format!(
                "each further work copy must be a folder of its own in {}: {}",
                folder.display(),
                copy.display()
            ));
        }
    }
    Ok(Some((folder.to_path_buf(), copies)))
}

/// The request's scratch folder, checked: a real folder of this user's, closed to everyone else, outside the `others` the
/// fenced program can write, whose two parts are real folders with nothing in them. Bubblewrap then binds the parts by
/// their path. No fenced program was ever shown the folder above them, and nothing has run in this one yet, so there is
/// nobody who could put a link in their place.
fn check_scratch(spec: &Spec, others: &[(&str, &Path)]) -> Result<Option<PathBuf>, Error> {
    let Some(named) = &spec.scratch else {
        if !spec.memory_dirs.is_empty() || spec.home_on_disk {
            return refused(
                "a home on the disk and folders kept in memory need a scratch folder".into(),
            );
        }
        return Ok(None);
    };
    let dir = validate_real_dir(named, "the scratch folder")?;
    let shown = dir.display();
    if std::fs::symlink_metadata(&dir)?.mode() & 0o077 != 0 {
        return refused(format!(
            "the scratch folder must be this user's alone (mode 0700): {shown}"
        ));
    }
    for (_, other) in others {
        if within(&dir, other) || within(other, &dir) {
            return refused(format!(
                "the scratch folder must not be inside a folder the fenced program can write, nor hold one: {shown} and {}",
                other.display()
            ));
        }
    }
    for part in [scratch::TMP, scratch::VAR_TMP] {
        let part = validate_real_dir(&dir.join(part), "the scratch folder's part")?;
        if std::fs::read_dir(&part)?.next().is_some() {
            return refused(format!(
                "the scratch folder is not new: something is in {}",
                part.display()
            ));
        }
    }
    for kept in &spec.memory_dirs {
        let path = Path::new(kept);
        if !is_tidy_absolute(path)
            || path.parent() != Some(Path::new("/tmp"))
            || kept == SANDBOX_HOME
        {
            return refused(format!(
                "a folder kept in memory must lie right below /tmp and not be the home: {kept:?}"
            ));
        }
    }
    Ok(Some(dir))
}

/// The folder of `/usr` that a fence shows empty, but for what it is asked to show there.
const LOCAL_BIN: &str = "/usr/local/bin";

fn bind_read_only(argv: &mut Vec<OsString>, binds: Vec<&(String, String)>) {
    for (src, dst) in binds {
        argv.push("--ro-bind".into());
        argv.push(src.into());
        argv.push(dst.into());
    }
}

fn push(argv: &mut Vec<OsString>, items: &[&str]) {
    argv.extend(items.iter().map(OsString::from));
}

/// The argument list that starts `cmd` inside the fence `spec` describes: `systemd-run ... --` first when a scope
/// is asked for, then bubblewrap and its options, then the command. `fds` are the numbers of the descriptors the
/// list refers to; `caps` is what the bubblewrap in use offers. The list must be run from [`Spec::launch_dir`].
pub fn build_argv(
    spec: &Spec,
    cmd: &[OsString],
    fds: &Fds,
    caps: &Caps,
) -> Result<Vec<OsString>, Error> {
    if spec.socat_bridge && spec.relay.is_none() {
        return refused("the socat bridge needs a relay socket".to_string());
    }
    if spec.say_bridge && !spec.socat_bridge {
        return refused("saying who the bridge is needs the bridge".to_string());
    }
    if spec.workroom_port && !spec.socat_bridge {
        return refused("the bridge's second port needs the bridge".to_string());
    }
    // A program that may make namespaces of its own is a project's check: it has no way to the network.
    if spec.nested && spec.relay.is_some() {
        return refused(
            "a fence that may make sandboxes of its own has no relay to the network".to_string(),
        );
    }
    // The one exception to that rule, for the one agent whose program needs it. What holds its commands then is Claude
    // Code's own sandbox, so the settings that switch it on must be there.
    if spec.claude_commands {
        if spec.nested {
            return refused(
                "a fence is for a project's check (nested) or for Claude Code (claude_commands), not both"
                    .to_string(),
            );
        }
        if !spec
            .extra_ro_binds
            .iter()
            .any(|(_, dst)| dst == CLAUDE_SETTINGS_DIR)
        {
            return refused(format!(
                "a fence in which Claude Code makes sandboxes for its commands must show its managed settings at \
                 {CLAUDE_SETTINGS_DIR}"
            ));
        }
    }
    let bwrap = spec.bwrap_path();
    if !bwrap.is_absolute() {
        return refused(format!(
            "the bubblewrap to run must be named by an absolute path: {:?}",
            bwrap
        ));
    }
    let Layout {
        work,
        more_work,
        login,
        scratch,
    } = check_layout(spec)?;
    let etc = fds.etc;

    let mut argv: Vec<OsString> = spec.scope.as_ref().map(Scope::argv).unwrap_or_default();

    argv.push(bwrap.into_os_string());
    argv.push("--unshare-all".into());
    if caps.disable_userns && !spec.nested {
        // A user namespace of the sandbox's own is required: --unshare-all only tries to make one. bubblewrap's manual
        // of --disable-userns: "This option requires --unshare-user".
        push(&mut argv, &["--unshare-user"]);
        if !spec.claude_commands {
            push(&mut argv, &["--disable-userns"]);
        }
    }
    push(
        &mut argv,
        &["--die-with-parent", "--new-session", "--cap-drop", "ALL"],
    );
    // bubblewrap applies it as the last thing before the program, so its own calls are not held by it.
    argv.push("--seccomp".into());
    argv.push(fds.seccomp.to_string().into());
    if let (true, Some(status)) = (caps.json_status_fd, fds.status) {
        argv.push("--json-status-fd".into());
        argv.push(status.to_string().into());
    }
    push(
        &mut argv,
        &["--tmpfs", "/", "--proc", "/proc", "--dev", "/dev"],
    );
    // An empty /tmp of its own, and an empty /var/tmp: tools and test suites that keep their scratch files there (a unix
    // socket's path under it is short) find it, and nothing more of /var. A real folder, not a link to /tmp: a folder of
    // the host's below /var/tmp that a session binds (a data folder there) keeps its own path. Both are on the disk with
    // a scratch folder (bubblewrap mounts every bind with no set-user-ID and no devices), in memory without one.
    for (part, at) in [(scratch::TMP, "/tmp"), (scratch::VAR_TMP, "/var/tmp")] {
        match &scratch {
            Some(dir) => {
                argv.push("--bind".into());
                argv.push(dir.join(part).into_os_string());
                argv.push(at.into());
            }
            None => push(&mut argv, &["--dir", at]),
        }
        push(&mut argv, &["--chmod", "1777", at]);
    }
    // The home lies in /tmp. Where that is on the disk, a home that may hold a key gets memory of its own.
    let over_the_disk = scratch.is_some();
    let home = if over_the_disk && spec.home_in_memory() {
        "--tmpfs"
    } else {
        "--dir"
    };
    push(
        &mut argv,
        &[home, SANDBOX_HOME, "--chmod", "0700", SANDBOX_HOME],
    );
    for dir in &spec.memory_dirs {
        push(&mut argv, &["--tmpfs", dir, "--chmod", "0700", dir]);
    }
    push(
        &mut argv,
        &[
            "--ro-bind",
            "/usr",
            "/usr",
            "--symlink",
            "usr/bin",
            "/bin",
            "--symlink",
            "usr/sbin",
            "/sbin",
            "--symlink",
            "usr/lib",
            "/lib",
        ],
    );
    // Where the loader is on 64-bit x86. Other machines have no such folder.
    if Path::new("/usr/lib64").is_dir() {
        push(&mut argv, &["--symlink", "usr/lib64", "/lib64"]);
    }
    push(&mut argv, &["--tmpfs", LOCAL_BIN]);
    if let Some(node) = &spec.node_bin {
        argv.push("--ro-bind".into());
        argv.push(node.clone().into_os_string());
        argv.push("/usr/local/bin/node".into());
    }
    // What is shown by a name in that folder is put there while it can still be written. From the first bind that
    // covers the folder on, the request's binds keep their order: what comes after it is shown in what it brought.
    let covers = |(_, dst): &(String, String)| within(Path::new(LOCAL_BIN), Path::new(dst));
    let binds = &spec.extra_ro_binds;
    let (before, after) = binds.split_at(binds.iter().position(covers).unwrap_or(binds.len()));
    let (in_bin, mut others): (Vec<_>, Vec<_>) = before
        .iter()
        .partition(|(_, dst)| within(Path::new(dst), Path::new(LOCAL_BIN)));
    others.extend(after);
    bind_read_only(&mut argv, in_bin);
    push(&mut argv, &["--remount-ro", LOCAL_BIN]);
    if Path::new("/usr/bin/gh").exists() {
        push(&mut argv, &["--ro-bind", "/dev/null", "/usr/bin/gh"]);
    }
    push(
        &mut argv,
        &[
            "--dir",
            "/etc",
            "--ro-bind",
            "/etc/ld.so.cache",
            "/etc/ld.so.cache",
        ],
    );
    for (fd, dest) in [
        (etc.users, "/etc/passwd"),
        (etc.group, "/etc/group"),
        (etc.nsswitch, "/etc/nsswitch.conf"),
        (etc.hosts, "/etc/hosts"),
    ] {
        argv.push("--ro-bind-data".into());
        argv.push(fd.to_string().into());
        argv.push(dest.into());
    }

    if let Some(sock) = spec.relay.as_ref().map(|r| &r.name) {
        push(
            &mut argv,
            &[
                "--dir",
                "/run/workroom",
                "--chmod",
                "0700",
                "/run/workroom",
                "--bind",
            ],
        );
        argv.push(sock.into());
        argv.push(SANDBOX_EGRESS_SOCK.into());
    }

    let shown = if spec.work_same_place {
        PathBuf::from(SANDBOX_WORK)
    } else {
        work.clone()
    };
    bind_folder(&mut argv, caps, fds.work, &work, &shown, "work_copy")?;
    if spec.work_read_only {
        // The same bind, made read-only where it is mounted: the kernel refuses every write under it, whoever
        // the fenced program runs as. Nothing is mounted inside the work copy (the layout rules refuse it), so
        // no writable place is left under it.
        argv.push("--remount-ro".into());
        argv.push(shown.clone().into_os_string());
    }
    if let Some((folder, copies)) = &more_work {
        let place = match spec.work_same_place {
            true => Path::new(SANDBOX_MORE_WORK),
            false => folder,
        };
        push(&mut argv, &["--tmpfs"]);
        argv.push(place.into());
        for (at, copy) in copies.iter().enumerate() {
            let shown = place.join(copy.file_name().unwrap_or_default());
            let fd = fds.more_work.get(at).copied();
            bind_folder(&mut argv, caps, fd, copy, &shown, MORE_WORK)?;
            if spec.work_read_only {
                argv.push("--remount-ro".into());
                argv.push(shown.into_os_string());
            }
        }
        // A file put beside the copies would be in none of them and lost with the fence: writing one fails at once.
        argv.push("--remount-ro".into());
        argv.push(place.into());
    }
    argv.push("--chdir".into());
    argv.push(shown.into_os_string());

    if let Some(login) = login {
        bind_folder(&mut argv, caps, fds.login, &login, &login, "login_dir")?;
    }

    bind_read_only(&mut argv, others);

    push(
        &mut argv,
        &[
            "--clearenv",
            "--setenv",
            "PATH",
            "/usr/local/bin:/usr/bin:/bin",
            "--setenv",
            "HOME",
            SANDBOX_HOME,
            "--setenv",
            "TMPDIR",
            "/tmp",
            "--setenv",
            "LANG",
            "C.UTF-8",
            "--setenv",
            "LC_ALL",
            "C.UTF-8",
        ],
    );
    if spec.socat_bridge {
        for name in ["HTTP_PROXY", "http_proxy", "WORKROOM_PROXY_URL"] {
            push(&mut argv, &["--setenv", name, SANDBOX_PROXY_URL]);
        }
    }
    for (name, value) in &spec.env {
        argv.push("--setenv".into());
        argv.push(name.into());
        argv.push(value.into());
    }

    if spec.socat_bridge {
        let wrapper = bridge_wrapper(spec.workroom_port, spec.say_bridge);
        push(&mut argv, &["/bin/sh", "-c", &wrapper, "_"]);
    }
    // Hold the Node debugger's port before the program begins: run it under `<workroom> hold-ports -- …`, which binds
    // the port inside the fence (right loopback, right netns) and keeps it so past the exec into the program, so a Node
    // inspector is refused it (what the hold rests on is in `sys::hold_port`). The holder is the last thing the bridge
    // wrapper execs (`$@`), or the program bubblewrap execs when there is no wrapper, so the port is held in the fence's
    // own network either way.
    if let Some(holder) = &spec.hold_inspector {
        argv.push(holder.into());
        push(&mut argv, &[HOLD_PORTS, "--"]);
    }
    argv.extend(cmd.iter().cloned());
    Ok(argv)
}

/// Bind a writable folder at `shown`, which is its own path but for a work copy shown at [`SANDBOX_WORK`]: by its open
/// handle where the bubblewrap in use can, by path otherwise.
fn bind_folder(
    argv: &mut Vec<OsString>,
    caps: &Caps,
    fd: Option<i32>,
    folder: &Path,
    shown: &Path,
    label: &str,
) -> Result<(), Error> {
    match (caps.bind_fd, fd) {
        (true, Some(fd)) => {
            argv.push("--bind-fd".into());
            argv.push(fd.to_string().into());
        }
        (true, None) => {
            return refused(format!(
                "no open handle was given for {label}, and this bubblewrap binds folders by handle"
            ))
        }
        (false, _) => {
            argv.push("--bind".into());
            argv.push(folder.as_os_str().to_os_string());
        }
    }
    argv.push(shown.as_os_str().to_os_string());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;

    /// A bubblewrap's help text as far as the fence reads it: the needed options, and the three
    /// optional ones as the caller wants them.
    fn help(optional: &[&str]) -> String {
        NEEDED
            .iter()
            .chain(optional.iter())
            .map(|o| format!("    {o} ARG          what it does\n"))
            .collect()
    }

    fn fds() -> Fds {
        Fds {
            etc: EtcNumbers {
                users: 10,
                group: 11,
                nsswitch: 12,
                hosts: 13,
            },
            seccomp: 14,
            work: Some(20),
            more_work: Vec::new(),
            login: Some(21),
            status: None,
        }
    }

    /// Runs a bridge wrapper the way the fence does (`sh -c WRAPPER _ COMMAND...`), with `socat` replaced by `fake`,
    /// and says the exit code, stderr, and whether the command ran.
    fn wrapper_with_socat(wrapper: &str, name: &str, fake: &str) -> (Option<i32>, String, bool) {
        let base = scratch(name);
        let bin = base.join("bin");
        std::fs::create_dir(&bin).expect("a bin folder");
        script(&bin.join("socat"), fake);
        let ran = base.join("ran");
        let out = std::process::Command::new("/bin/sh")
            .args([
                "-c",
                wrapper,
                "_",
                "/bin/sh",
                "-c",
                &format!("touch '{}'", ran.display()),
            ])
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .output()
            .expect("the wrapper runs");
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
            ran.exists(),
        )
    }

    #[test]
    fn a_bridge_that_does_not_start_stops_the_run_and_says_why() {
        for (wrapper, name) in [
            (SOCAT_WRAPPER, "bridge-ends"),
            (SOCAT_WRAPPER_WORKROOM, "bridge-ends-2"),
        ] {
            let (code, err, ran) = wrapper_with_socat(wrapper, name, "exit 42");
            assert_eq!(code, Some(70), "{err}");
            assert!(!ran, "the command must not run without its bridge");
            assert!(
                err.contains("the network bridge did not start (socat ended with 42)"),
                "{err}"
            );
        }
    }

    #[test]
    fn a_bridge_that_never_answers_stops_the_run_after_a_second() {
        // The listener stays up but the port never answers: every probe (`-u ...`) fails.
        let fake = "case \"$1\" in -u) exit 1 ;; *) exec sleep 60 ;; esac";
        let (code, err, ran) = wrapper_with_socat(SOCAT_WRAPPER, "bridge-silent", fake);
        assert_eq!(code, Some(70), "{err}");
        assert!(!ran, "the command must not run without its bridge");
        assert!(
            err.contains("did not answer on 127.0.0.1:8080 within a second"),
            "{err}"
        );
    }

    #[test]
    fn a_bridge_that_answers_runs_the_command() {
        let fake = "case \"$1\" in -u) exit 0 ;; *) exec sleep 60 ;; esac";
        let (code, err, ran) = wrapper_with_socat(SOCAT_WRAPPER_WORKROOM, "bridge-up", fake);
        assert_eq!(code, Some(0), "{err}");
        assert!(ran, "the command runs once its bridge answers");
    }

    #[test]
    fn a_command_does_not_run_until_the_proxy_knows_the_bridge() {
        let fake = |answer: &str| {
            format!(
                "case \"$1\" in -u) exit 0 ;; -t) cat >/dev/null; printf '{answer}' ;; *) exec sleep 60 ;; esac"
            )
        };
        for (second, name) in [(false, "bridge-said"), (true, "bridge-said-2")] {
            let wrapper = bridge_wrapper(second, true);
            let yes = fake("HTTP/1.1 200 OK\\r\\n\\r\\n");
            let (code, err, ran) = wrapper_with_socat(&wrapper, name, &yes);
            assert_eq!((code, ran), (Some(0), true), "{err}");
            // Refused with a reason, and no answer at all.
            let refused = "HTTP/1.1 403 Forbidden\\r\\n\\r\\nworkroom: refused: why not\\n";
            for (answer, why) in [(refused, "why not"), ("", "not started")] {
                let (code, err, ran) = wrapper_with_socat(&wrapper, name, &fake(answer));
                assert_eq!((code, ran), (Some(70), false), "{err}");
                assert!(err.contains(why), "{err}");
            }
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fence-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch folder");
        std::fs::canonicalize(&dir).expect("its real path")
    }

    /// A program at `path` that can be run at once: `body` behind `#!/bin/sh`, mode 0755. It is written by a child
    /// process. A file this process had open for writing can still be open in a child that another test's thread
    /// forked at that moment, and running the file then fails with "Text file busy".
    fn script(path: &Path, body: &str) {
        use std::io::Write;
        let mut writer = Command::new("/bin/sh")
            .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
            .arg(path)
            .stdin(Stdio::piped())
            .spawn()
            .expect("a shell");
        let mut input = writer.stdin.take().expect("its input");
        input
            .write_all(format!("#!/bin/sh\n{body}").as_bytes())
            .expect("written");
        drop(input);
        assert!(writer.wait().expect("ended").success(), "not written");
    }

    fn spec(work: &Path) -> Spec {
        Spec {
            work_copy: work.to_path_buf(),
            node_bin: Some("/opt/node".into()),
            ..Spec::default()
        }
    }

    fn list(spec: &Spec, cmd: &[&str], fds: &Fds, caps: &Caps) -> Result<Vec<String>, Error> {
        let cmd: Vec<OsString> = cmd.iter().map(OsString::from).collect();
        build_argv(spec, &cmd, fds, caps).map(|argv| {
            argv.iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect()
        })
    }

    fn why(result: Result<Vec<String>, Error>) -> String {
        result.expect_err("a refusal").to_string()
    }

    #[test]
    fn the_profile_shares_nothing_and_ends_with_the_command() {
        let work = scratch("plain");
        let argv = list(&spec(&work), &["/bin/true"], &fds(), &Caps::default()).expect("a list");
        assert_eq!(
            argv[0], DEFAULT_BWRAP,
            "the program is named by absolute path"
        );
        for flag in [
            "--unshare-all",
            "--die-with-parent",
            "--new-session",
            "--clearenv",
        ] {
            assert!(argv.contains(&flag.to_string()), "{flag} is missing");
        }
        assert!(
            !argv.iter().any(|a| a == "--share-net"),
            "the network must not be shared"
        );
        assert!(
            !argv.iter().any(|a| a == SANDBOX_EGRESS_SOCK),
            "no relay was asked for"
        );
        assert!(argv.windows(2).any(|w| w == ["--seccomp", "14"]));
        assert_eq!(argv.last().map(String::as_str), Some("/bin/true"));
        let at = argv
            .iter()
            .position(|a| a == "/etc/passwd")
            .expect("the passwd bind");
        assert_eq!(&argv[at - 2..at], ["--ro-bind-data", "10"]);
    }

    #[test]
    fn asking_to_hold_the_debugger_port_runs_the_command_under_the_holder() {
        let work = scratch("hold-port");
        // Without the ask, the command is the tail as it always was.
        let plain = list(
            &spec(&work),
            &["/bin/agent", "--go"],
            &fds(),
            &Caps::default(),
        )
        .expect("a list");
        assert_eq!(
            &plain[plain.len() - 2..],
            ["/bin/agent", "--go"],
            "with no hold the command is the plain tail"
        );
        // With it, the holder binary runs the command: `<holder> hold-ports -- <command>`.
        let asked = Spec {
            hold_inspector: Some("/opt/workroom/wall/workroom".into()),
            ..spec(&work)
        };
        let argv = list(&asked, &["/bin/agent", "--go"], &fds(), &Caps::default()).expect("a list");
        assert_eq!(
            &argv[argv.len() - 5..],
            [
                "/opt/workroom/wall/workroom",
                HOLD_PORTS,
                "--",
                "/bin/agent",
                "--go"
            ],
            "the holder, its subcommand and a separator come right before the command: {argv:?}"
        );
    }

    #[test]
    fn a_work_copy_shown_at_the_same_place_is_the_one_folder_under_another_name() {
        let work = scratch("same-place");
        let own = work.to_string_lossy().into_owned();
        let asked = Spec {
            work_same_place: true,
            ..spec(&work)
        };
        let argv = list(&asked, &["/bin/true"], &fds(), &Caps::default()).expect("a list");
        let bound: Vec<&[String]> = argv
            .windows(3)
            .filter(|w| w[0] == "--bind" || w[0] == "--bind-fd")
            .collect();
        assert_eq!(bound, [["--bind", own.as_str(), SANDBOX_WORK]], "{argv:?}");
        let at = argv.iter().position(|a| a == "--chdir").expect("a folder");
        assert_eq!(argv[at + 1], SANDBOX_WORK);
        // But for that name the list is the one of the same request without it.
        let plain = list(&spec(&work), &["/bin/true"], &fds(), &Caps::default()).expect("a list");
        let named: Vec<String> = argv
            .iter()
            .enumerate()
            .map(|(i, a)| {
                if a == SANDBOX_WORK || (i > 0 && argv[i - 1] == "--chdir") {
                    own.clone()
                } else {
                    a.clone()
                }
            })
            .collect();
        assert_eq!(named, plain);
        assert!(asked.to_options().contains(&"--work-same-place".into()));
        // Nothing may be shown over it, in it or under it.
        for dst in [SANDBOX_WORK, "/workroom", "/workroom/work/bin"] {
            let covered = Spec {
                extra_ro_binds: vec![("/opt".into(), dst.into())],
                ..asked.clone()
            };
            let said = why(list(&covered, &["/bin/true"], &fds(), &Caps::default()));
            assert!(
                said.contains("the place the work copy is shown at"),
                "{said}"
            );
        }
    }

    #[test]
    fn further_work_copies_are_shown_and_held_as_the_work_copy_is() {
        let base = scratch("more-work");
        let folder = |name: &str| {
            std::fs::create_dir_all(base.join(name)).expect("a folder");
            base.join(name)
        };
        let (work, one, two) = (folder("work"), folder("more/one"), folder("more/two"));
        let words = |p: &Path| p.to_string_lossy().into_owned();
        let asked = Spec {
            more_work: vec![one.clone(), two.clone()],
            ..spec(&work)
        };
        let caps = Caps::default();
        let argv = list(&asked, &["/bin/true"], &fds(), &caps).expect("a list");
        // The list is the one without them, and right after the work copy's bind one for each.
        let plain = list(&spec(&work), &["/bin/true"], &fds(), &caps).expect("a list");
        let at = argv.iter().position(|a| a == "--chdir").expect("a folder");
        let (more, one, two) = (words(&base.join("more")), words(&one), words(&two));
        #[rustfmt::skip]
        assert_eq!(argv[at - 10..at], [
            "--tmpfs", &more, "--bind", &one, &one, "--bind", &two, &two, "--remount-ro", &more,
        ]);
        assert_eq!([&argv[..at - 10], &argv[at..]].concat(), plain);
        // The same at the one place, each under its own name.
        let same = Spec {
            work_same_place: true,
            ..asked.clone()
        };
        let argv = list(&same, &["/bin/true"], &fds(), &caps).expect("a list");
        let at = argv.iter().position(|a| a == "--chdir").expect("a folder");
        let (in_one, in_two) = ("/workroom/more/one", "/workroom/more/two");
        #[rustfmt::skip]
        assert_eq!(argv[at - 10..at + 2], [
            "--tmpfs", SANDBOX_MORE_WORK, "--bind", &one, in_one, "--bind", &two, in_two,
            "--remount-ro", SANDBOX_MORE_WORK, "--chdir", SANDBOX_WORK,
        ]);
        // Read-only with the work copy, and bound by their own handles where bubblewrap can.
        let held = Spec {
            work_read_only: true,
            ..asked.clone()
        };
        let by_handle = Caps {
            bind_fd: true,
            ..Caps::default()
        };
        let handles = Fds {
            more_work: vec![31, 32],
            ..fds()
        };
        let argv = list(&held, &["/bin/true"], &handles, &by_handle).expect("a list");
        let at = argv.iter().position(|a| a == "--chdir").expect("a folder");
        #[rustfmt::skip]
        assert_eq!(argv[at - 14..at], [
            "--tmpfs", &more, "--bind-fd", "31", &one, "--remount-ro", &one,
            "--bind-fd", "32", &two, "--remount-ro", &two, "--remount-ro", &more,
        ]);
        assert!(handles.all().ends_with(&[31, 32]), "they stay open");
        let said = why(list(&held, &["/bin/true"], &fds(), &by_handle));
        assert!(said.contains("no open handle"), "{said}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_further_work_copy_lies_in_no_other_folder_and_nothing_is_put_on_it() {
        let base = scratch("more-layout");
        for name in ["work/in", "more/one/in", "more/two", "other/one", "login"] {
            std::fs::create_dir_all(base.join(name)).expect("a folder");
        }
        std::os::unix::fs::symlink(base.join("login"), base.join("link")).expect("a link");
        let fine = Spec {
            more_work: vec![base.join("more/one"), base.join("more/two")],
            login_dir: Some(base.join("login")),
            ..spec(&base.join("work"))
        };
        let none = Caps::default();
        assert!(list(&fine, &["/bin/true"], &fds(), &none).is_ok());
        let one = base.join("more/one").to_string_lossy().into_owned();
        let refusal = |change: &dyn Fn(&mut Spec)| {
            let mut s = fine.clone();
            change(&mut s);
            why(list(&s, &["/bin/true"], &fds(), &none))
        };
        for bad in ["work", "more/one/in", "more", "more/two", "other/one"] {
            let said = refusal(&|s| s.more_work.push(base.join(bad)));
            assert!(said.contains("a folder of its own in"), "{bad}: {said}");
        }
        assert!(refusal(&|s| s.more_work.push(base.join("link"))).contains("link"));
        let top = Spec {
            more_work: vec!["/".into()],
            ..fine.clone()
        };
        assert!(list(&top, &["/bin/true"], &fds(), &none).is_err());
        // The folder they are in is covered, so neither the work copy nor the login folder lies in it.
        for bad in ["work", "login", "work/in"] {
            let said = refusal(&|s| s.more_work = vec![base.join(bad)]);
            assert!(said.contains("inside one another"), "{bad}: {said}");
        }
        for (source, place) in [(&one[..], "/opt/x"), ("/opt/x", &one)] {
            let said = refusal(&|s| s.extra_ro_binds = vec![(source.into(), place.into())]);
            assert!(said.contains("inside more_work"), "{said}");
        }
        for place in [
            SANDBOX_MORE_WORK,
            "/workroom/more/one/bin",
            "/workroom/more/new",
        ] {
            let said = refusal(&|s| {
                s.work_same_place = true;
                s.extra_ro_binds = vec![("/opt/x".into(), place.into())]
            });
            assert!(
                said.contains("the place the work copy is shown at"),
                "{said}"
            );
        }
        let program = Some(base.join("more/two/program"));
        assert!(refusal(&|s| s.node_bin = program.clone()).contains("inside more_work"));
        assert!(refusal(&|s| s.status_file = program.clone()).contains("inside more_work"));
        assert!(refusal(&|s| s.bwrap = program.clone()).contains("can write"));
        assert!(fine.writable().contains(&base.join("more/two").as_path()));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_work_copy_asked_read_only_is_remounted_so_right_after_its_bind() {
        let work = scratch("read-only");
        let shown = work.to_string_lossy().into_owned();
        let remounts = |argv: &[String]| -> Vec<String> {
            argv.windows(2)
                .filter(|w| w[0] == "--remount-ro")
                .map(|w| w[1].clone())
                .collect()
        };
        let plain = list(&spec(&work), &["/bin/true"], &fds(), &Caps::default()).expect("a list");
        assert!(
            !remounts(&plain).contains(&shown),
            "a work copy is writable unless the request says otherwise"
        );
        let asked = Spec {
            work_read_only: true,
            ..spec(&work)
        };
        for caps in [
            Caps::default(),
            Caps {
                bind_fd: true,
                ..Caps::default()
            },
        ] {
            let argv = list(&asked, &["/bin/true"], &fds(), &caps).expect("a list");
            assert!(remounts(&argv).contains(&shown), "{argv:?}");
            let bound = argv
                .iter()
                .position(|a| a == "--bind" || a == "--bind-fd")
                .expect("the work copy's bind");
            assert_eq!(
                &argv[bound + 3..bound + 5],
                ["--remount-ro".to_string(), shown.clone()],
                "the remount follows the work copy's own bind: {argv:?}"
            );
        }
        assert!(asked
            .to_options()
            .contains(&std::ffi::OsString::from("--work-read-only")));
    }

    #[test]
    fn var_tmp_is_an_empty_folder_of_the_sandboxs_own_and_nothing_more_of_var() {
        let work = scratch("var-tmp");
        let argv = list(&spec(&work), &["/bin/true"], &fds(), &Caps::default()).expect("a list");
        let at = argv
            .iter()
            .position(|a| a == "/var/tmp")
            .expect("a /var/tmp");
        assert_eq!(argv[at - 1], "--dir", "{argv:?}");
        assert_eq!(
            &argv[at + 1..at + 4],
            ["--chmod", "1777", "/var/tmp"],
            "{argv:?}"
        );
        // A folder, never a link: a bind below /var/tmp must keep its path.
        assert!(
            !argv
                .windows(3)
                .any(|w| w[0] == "--symlink" && w[2] == "/var/tmp"),
            "{argv:?}"
        );
        // Nothing of the machine's /var is shown.
        assert!(
            !argv
                .windows(2)
                .any(|w| w[0].ends_with("bind") && w[1].starts_with("/var")),
            "{argv:?}"
        );
    }

    /// A request with a new scratch folder in `base`, and the folder, which is gone when it is dropped.
    fn with_scratch(base: &Path) -> (Spec, scratch::Scratch) {
        let work = base.join("work");
        std::fs::create_dir_all(&work).expect("a folder");
        let made = scratch::make(&base.join("scratch"), "s").expect("made");
        let asked = Spec {
            scratch: Some(made.dir()),
            ..spec(&work)
        };
        (asked, made)
    }

    /// What is mounted or made at `at`: the option, and what stands between it and the place.
    fn put_at<'a>(argv: &'a [String], at: &str) -> Vec<&'a str> {
        let i = argv.iter().position(|a| a == at).expect("the place");
        let from = (0..i).rev().find(|&n| argv[n].starts_with("--"));
        argv[from.expect("an option")..i]
            .iter()
            .map(String::as_str)
            .collect()
    }

    #[test]
    fn scratch_files_are_on_the_disk_and_the_home_stays_in_memory() {
        let base = scratch("scratch-binds");
        let (asked, made) = with_scratch(&base);
        let argv = list(&asked, &["/bin/true"], &fds(), &Caps::default()).expect("a list");
        for (part, at) in [("tmp", "/tmp"), ("var-tmp", "/var/tmp")] {
            let from = made.dir().join(part).to_string_lossy().into_owned();
            assert_eq!(put_at(&argv, at), ["--bind", from.as_str()]);
            assert!(argv.windows(3).any(|w| w == ["--chmod", "1777", at]));
        }
        assert_eq!(put_at(&argv, SANDBOX_HOME), ["--tmpfs"]);
        assert!(argv
            .windows(3)
            .any(|w| w == ["--chmod", "0700", SANDBOX_HOME]));
        // The folder above the two parts is never shown.
        let above = made.dir().to_string_lossy().into_owned();
        assert!(!argv.contains(&above), "{argv:?}");
        // A folder a program is known to keep such things in stays in memory too.
        let kept = Spec {
            memory_dirs: vec!["/tmp/kept-1000".into()],
            ..asked.clone()
        };
        let argv = list(&kept, &["/bin/true"], &fds(), &Caps::default()).expect("a list");
        assert_eq!(put_at(&argv, "/tmp/kept-1000"), ["--tmpfs"]);
        for bad in [
            "/tmp",
            "/tmp/a/b",
            "/etc",
            "tmp/a",
            "/tmp/../etc",
            SANDBOX_HOME,
        ] {
            let bad = Spec {
                memory_dirs: vec![bad.into()],
                ..asked.clone()
            };
            assert!(why(list(&bad, &["/bin/true"], &fds(), &Caps::default()))
                .contains("right below /tmp"));
        }
    }

    #[test]
    fn a_home_goes_to_the_disk_only_where_nothing_given_can_hold_a_secret() {
        let base = scratch("scratch-home");
        let (asked, _made) = with_scratch(&base);
        let (keys, plain) = (base.join("keys"), base.join("plain"));
        for dir in [&keys, &plain, &base.join("login"), &base.join("sock")] {
            std::fs::create_dir(dir).expect("a folder");
        }
        std::fs::write(keys.join("deploy.pem"), "").expect("a file");
        std::fs::write(plain.join("table.csv"), "").expect("a file");
        let _socket = UnixListener::bind(base.join("sock/relay.sock")).expect("a socket");
        let text = |p: &Path| p.to_string_lossy().into_owned();
        let bind = |src: &Path, dst: &str| vec![(text(src), dst.to_string())];
        let env = |n: &str, v: &str| BTreeMap::from([(n.to_string(), v.to_string())]);
        let may = Spec {
            home_on_disk: true,
            env: env("PIP_FIND_LINKS", "/srv/packages"),
            extra_ro_binds: bind(&plain, "/opt/ref/plain"),
            ..asked.clone()
        };
        let home = |spec: &Spec| {
            let argv = list(spec, &["/bin/true"], &fds(), &Caps::default()).expect("a list");
            put_at(&argv, SANDBOX_HOME)[0].to_string()
        };
        assert_eq!(home(&may), "--dir", "in /tmp, which is on the disk");
        let not_asked = Spec {
            home_on_disk: false,
            ..may.clone()
        };
        assert_eq!(home(&not_asked), "--tmpfs", "never without being asked for");
        for (what, given) in [
            (
                "a login folder",
                Spec {
                    login_dir: Some(base.join("login")),
                    ..may.clone()
                },
            ),
            (
                "a way to the network",
                Spec {
                    relay: Some(Relay {
                        dir: base.join("sock"),
                        name: "relay.sock".into(),
                    }),
                    ..may.clone()
                },
            ),
            (
                "a key in a variable",
                Spec {
                    env: env("DEPLOY_API_KEY", "x"),
                    ..may.clone()
                },
            ),
            (
                "a password in an address",
                Spec {
                    env: env("DATABASE_URL", "postgres://me:word@db/x"),
                    ..may.clone()
                },
            ),
            (
                "the sign-in's place",
                Spec {
                    extra_ro_binds: bind(&plain, SIGN_IN_DIR),
                    ..may.clone()
                },
            ),
            (
                "a key file",
                Spec {
                    extra_ro_binds: bind(&keys.join("deploy.pem"), "/opt/ref/d"),
                    ..may.clone()
                },
            ),
            (
                "a folder with a key file in it",
                Spec {
                    extra_ro_binds: bind(&keys, "/opt/ref/keys"),
                    ..may.clone()
                },
            ),
        ] {
            assert_eq!(home(&given), "--tmpfs", "{what}");
        }
    }

    #[test]
    fn a_scratch_folder_that_is_not_new_private_and_apart_is_refused() {
        let base = scratch("scratch-rules");
        let (asked, made) = with_scratch(&base);
        let refusal = |s: &Spec| why(list(s, &["/bin/true"], &fds(), &Caps::default()));
        let at = |dir: PathBuf| Spec {
            scratch: Some(dir),
            ..asked.clone()
        };
        assert!(list(&asked, &["/bin/true"], &fds(), &Caps::default()).is_ok());
        // Nothing of the machine's is bound from or run out of it, as with the work copy.
        let inside = made.dir().join("tmp/x").to_string_lossy().into_owned();
        let bound = Spec {
            extra_ro_binds: vec![(inside, "/opt/x".into())],
            ..asked.clone()
        };
        assert!(refusal(&bound).contains("must not be inside the scratch folder"));
        assert!(asked.writable().contains(&made.dir().as_path()));
        // One that was used, or is shared with others, or lies where the program can write.
        std::fs::write(made.dir().join("tmp/old"), "x").expect("a file");
        assert!(refusal(&asked).contains("is not new"));
        std::fs::remove_file(made.dir().join("tmp/old")).expect("removed");
        std::fs::set_permissions(made.dir(), std::fs::Permissions::from_mode(0o755)).expect("mode");
        assert!(refusal(&asked).contains("this user's alone"));
        std::fs::set_permissions(made.dir(), std::fs::Permissions::from_mode(0o700)).expect("mode");
        let in_work = scratch::make(&base.join("work/s"), "s").expect("made");
        assert!(refusal(&at(in_work.dir())).contains("must not be inside a folder"));
        // A link in the place of the folder, or of one of its parts.
        std::os::unix::fs::symlink(made.dir(), base.join("link")).expect("a link");
        assert!(refusal(&at(base.join("link"))).contains("symlink"));
        std::fs::remove_dir(made.dir().join("var-tmp")).expect("removed");
        std::os::unix::fs::symlink("/etc", made.dir().join("var-tmp")).expect("a link");
        assert!(refusal(&asked).contains("symlink"));
        let none = Spec {
            scratch: None,
            home_on_disk: true,
            ..asked.clone()
        };
        assert!(refusal(&none).contains("need a scratch folder"));
    }

    #[test]
    fn the_node_program_is_named_in_the_request_and_obeys_the_bind_rules() {
        let work = scratch("node");
        let caps = Caps::default();
        // Named: bound read-only at its place.
        let argv = list(&spec(&work), &["/bin/true"], &fds(), &caps).expect("a list");
        let at = argv
            .iter()
            .position(|a| a == "/usr/local/bin/node")
            .expect("the node bind");
        assert_eq!(&argv[at - 2..at], ["--ro-bind", "/opt/node"]);
        // Not named: none is bound, and none is looked for (the place itself stays hidden and read-only).
        let none = Spec {
            node_bin: None,
            ..spec(&work)
        };
        let argv = list(&none, &["/bin/true"], &fds(), &caps).expect("a list");
        assert!(!argv.iter().any(|a| a == "/usr/local/bin/node"), "{argv:?}");
        let at = argv
            .iter()
            .position(|a| a == "--remount-ro")
            .expect("the remount");
        assert_eq!(argv[at + 1], "/usr/local/bin");
        assert_eq!(&argv[at - 2..at], ["--tmpfs", "/usr/local/bin"]);
        // A name the fenced program could put a file of its own behind is refused.
        for (bad, words) in [
            ("node", "absolute path"),
            ("bin/node", "absolute path"),
            ("/opt/../opt/node", "absolute path"),
            (
                &format!("{}/node", work.display()) as &str,
                "must not be inside work_copy",
            ),
            (
                &format!("{}/tools/node", work.display()) as &str,
                "must not be inside work_copy",
            ),
        ] {
            let asked = Spec {
                node_bin: Some(bad.into()),
                ..spec(&work)
            };
            let said = why(list(&asked, &["/bin/true"], &fds(), &caps));
            assert!(
                said.contains("the node program") && said.contains(words),
                "{bad}: {said}"
            );
        }
        let _ = std::fs::remove_dir_all(&work);
    }

    #[test]
    fn the_node_program_is_a_real_file_that_can_be_run() {
        let base = scratch("node-file");
        let real = base.join("node");
        std::fs::write(&real, "#!/bin/sh\n").expect("a file");
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o755)).expect("mode");
        check_node(&real).expect("a plain file that can be run, by its real path");
        let link = base.join("node-link");
        std::os::unix::fs::symlink(&real, &link).expect("a link");
        let said = check_node(&link).expect_err("a link").to_string();
        assert!(said.contains("not a plain file"), "{said}");
        let through = base.join("dir-link");
        std::os::unix::fs::symlink(&base, &through).expect("a link");
        let said = check_node(&through.join("node"))
            .expect_err("a link in the path")
            .to_string();
        assert!(said.contains("by its real path"), "{said}");
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o644)).expect("mode");
        assert!(check_node(&real).is_err(), "a file that cannot be run");
        assert!(check_node(&base).is_err(), "a folder");
        assert!(check_node(&base.join("missing")).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_bubblewrap_where_the_fenced_program_can_write_is_refused_before_it_is_asked() {
        let base = scratch("bwrap-place");
        let (work, login, apart) = (base.join("work"), base.join("login"), base.join("apart"));
        for dir in [&work, &login, &apart] {
            std::fs::create_dir(dir).expect("a folder");
        }
        let writable = [work.as_path(), login.as_path()];
        // Inside the work copy or the login folder, whether or not the file is there yet.
        for inside in [
            work.join("bwrap"),
            work.join("bin/bwrap"),
            login.join("bwrap"),
        ] {
            let said = check_bwrap_place(&inside, &writable)
                .expect_err("refused")
                .to_string();
            assert!(
                said.contains("where the fenced program can write"),
                "{said}"
            );
        }
        // A link that stands elsewhere and leads back in.
        std::fs::write(work.join("bwrap"), "#!/bin/sh\n").expect("a file");
        std::os::unix::fs::symlink(work.join("bwrap"), apart.join("bwrap")).expect("a link");
        let said = check_bwrap_place(&apart.join("bwrap"), &writable)
            .expect_err("refused")
            .to_string();
        assert!(
            said.contains("where the fenced program can write"),
            "{said}"
        );
        // Control: a file that is elsewhere, and the default one.
        std::fs::write(apart.join("own"), "#!/bin/sh\n").expect("a file");
        check_bwrap_place(&apart.join("own"), &writable)
            .expect("elsewhere is not refused by this rule");
        check_bwrap_place(Path::new(DEFAULT_BWRAP), &writable).expect("the default");
        // The request's own check uses its work copy and its login folder.
        let mut s = spec(&work);
        s.bwrap = Some(work.join("bwrap"));
        assert!(s.check_bwrap_place().is_err());
        s.bwrap = Some(apart.join("own"));
        s.check_bwrap_place().expect("elsewhere");
        // Asking is where the program would be run: a file in the work copy that leaves a mark when run is
        // refused by `read` and leaves none, through its own name and through the link.
        let mark = base.join("ran");
        script(
            &work.join("bwrap"),
            &format!("echo ran > {}\n", mark.display()),
        );
        for named in [work.join("bwrap"), apart.join("bwrap")] {
            let said = Caps::read(&named, &writable)
                .expect_err("refused")
                .to_string();
            assert!(
                said.contains("where the fenced program can write"),
                "{said}"
            );
            assert!(!mark.exists(), "{} was run", named.display());
        }
        // Control: asked with no folder to keep clear of, the same file is run (and is no bubblewrap).
        assert!(Caps::read(&work.join("bwrap"), &[]).is_err());
        assert!(mark.exists(), "the control did not run the file");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_folder_named_untidily_is_judged_as_the_folder_the_fence_uses() {
        // `missing/..` and `a-file/..` lead the kernel nowhere. Tidied by text, as the fence tidies a folder's
        // name, each spelling below is the work copy or the login folder. Judged as written, the first two
        // would let a program inside the folder through.
        let base = scratch("untidy");
        let (work, login, apart) = (base.join("work"), base.join("login"), base.join("apart"));
        std::fs::write(base.join("a-file"), "").expect("a file");
        let mark = base.join("ran");
        let leaves_a_mark = format!("echo ran > {}\n", mark.display());
        for dir in [&work, &login, &apart] {
            std::fs::create_dir(dir).expect("a folder");
            script(&dir.join("bwrap"), &leaves_a_mark);
        }
        for through in ["missing/..", "a-file/..", "apart/..", "."] {
            let (work_named, login_named) = (
                base.join(through).join("work"),
                base.join(through).join("login"),
            );
            // Asking is where the program would be run: it is refused and leaves no mark.
            for (inside, named) in [(&work, &work_named), (&login, &login_named)] {
                let said = Caps::read(&inside.join("bwrap"), &[named.as_path()])
                    .expect_err("refused")
                    .to_string();
                assert!(
                    said.contains("where the fenced program can write"),
                    "{}: {said}",
                    named.display()
                );
                assert!(
                    !mark.exists(),
                    "the file was run, with its folder named {}",
                    named.display()
                );
            }
            // The request's own check, which the layout rules apply before a fence is built.
            let mut s = spec(&work_named);
            s.login_dir = Some(login_named);
            for inside in [&work, &login] {
                s.bwrap = Some(inside.join("bwrap"));
                assert!(s.check_bwrap_place().is_err(), "{through}");
            }
            // The launcher starts in the folder the rules judged, not where the name leads the kernel.
            assert_eq!(s.launch_dir().expect("tidied"), work, "{through}");
            s.relay = Some(Relay {
                dir: base.join(through).join("apart"),
                name: "relay.sock".into(),
            });
            assert_eq!(s.launch_dir().expect("tidied"), apart, "{through}");
        }
        // Control: under the same untidy names a file outside those folders is run when asked (and is no
        // bubblewrap), so the mark can appear.
        let (work_named, login_named) =
            (base.join("missing/../work"), base.join("missing/../login"));
        let folders = [work_named.as_path(), login_named.as_path()];
        assert!(Caps::read(&apart.join("bwrap"), &folders).is_err());
        assert!(mark.exists(), "the control did not run its file");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_folder_name_with_two_readings_keeps_a_program_out_of_both() {
        // `x` is a link to `q/r`, so `x/../work` is `work` by its text (the fence's reading) and `q/work` to the
        // kernel. A program in either is refused and is not run; the words say which reading it was.
        let base = scratch("two-readings");
        let (work, other, apart) = (base.join("work"), base.join("q/work"), base.join("apart"));
        std::fs::create_dir_all(base.join("q/r")).expect("folders");
        std::os::unix::fs::symlink(base.join("q/r"), base.join("x")).expect("a link");
        let mark = base.join("ran");
        let leaves_a_mark = format!("echo ran > {}\n", mark.display());
        for dir in [&work, &other, &apart] {
            std::fs::create_dir(dir).expect("a folder");
            script(&dir.join("bwrap"), &leaves_a_mark);
        }
        let named = base.join("x/../work");
        assert_eq!(
            std::fs::canonicalize(&named).expect("it leads somewhere"),
            other
        );
        for (inside, words) in [
            (&work, "where the fenced program can write"),
            (&other, "leads as it is written"),
        ] {
            let said = Caps::read(&inside.join("bwrap"), &[named.as_path()])
                .expect_err("refused")
                .to_string();
            assert!(said.contains(words), "{}: {said}", inside.display());
            assert!(!mark.exists(), "the file in {} was run", inside.display());
        }
        // Control: a file in neither folder is run when asked under the same name (and is no bubblewrap).
        assert!(Caps::read(&apart.join("bwrap"), &[named.as_path()]).is_err());
        assert!(mark.exists(), "the control did not run its file");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_tidy_absolute_name_has_no_dots_and_no_doubled_or_trailing_slash() {
        for tidy in ["/", "/a", "/a/b c/.d", "/a/..b"] {
            assert!(is_tidy_absolute(Path::new(tidy)), "{tidy}");
        }
        for not in [
            "", "a", "a/b", "./a", "../a", "/a/", "/a//b", "/a/./b", "/a/../b", "/a/b/..", "/a/b/.",
        ] {
            assert!(!is_tidy_absolute(Path::new(not)), "{not}");
        }
    }

    #[test]
    fn a_program_named_through_a_link_is_refused_wherever_the_link_leads_now() {
        let base = scratch("program-link");
        let (work, login, apart) = (base.join("work"), base.join("login"), base.join("apart"));
        for dir in [&work, &login, &apart] {
            std::fs::create_dir(dir).expect("a folder");
        }
        let writable = [work.as_path(), login.as_path()];
        let real_path = "must be named by its real path";
        // A link that stands outside the folders and leads to the real program, also outside.
        std::os::unix::fs::symlink(DEFAULT_BWRAP, apart.join("bwrap")).expect("a link");
        let said = check_bwrap_place(&apart.join("bwrap"), &writable)
            .expect_err("refused")
            .to_string();
        assert!(said.contains(real_path), "{said}");
        // The path passes through the login folder by a link, and for
        // now leads out of it again to the real program. A fenced program could change where it leads between
        // this check and a later run. `read` refuses it and does not run it: if it were run, the real
        // bubblewrap would answer and `read` would not fail.
        std::os::unix::fs::symlink("/usr/bin", login.join("sub")).expect("a link");
        std::os::unix::fs::symlink(login.join("sub"), apart.join("l")).expect("a link");
        let through = apart.join("l/bwrap");
        assert_eq!(
            std::fs::canonicalize(&through).expect("it leads somewhere"),
            Path::new(DEFAULT_BWRAP)
        );
        let said = Caps::read(&through, &writable)
            .expect_err("refused")
            .to_string();
        assert!(said.contains(real_path), "{said}");
        // Dots in a path are no real path either.
        std::fs::write(apart.join("own"), "#!/bin/sh\n").expect("a file");
        let dotted = apart.join("../apart/own");
        let said = check_bwrap_place(&dotted, &writable)
            .expect_err("refused")
            .to_string();
        assert!(said.contains(real_path), "{said}");
        // A program that is not there is refused by this rule, in the words the callers' tests know.
        let said = check_bwrap_place(&apart.join("not-there"), &writable)
            .expect_err("refused")
            .to_string();
        assert!(said.contains("cannot be run"), "{said}");
        // Control: the same programs by their real paths, and with no folder given the rule on links holds too.
        check_bwrap_place(&apart.join("own"), &writable).expect("a real path elsewhere");
        check_bwrap_place(Path::new(DEFAULT_BWRAP), &writable).expect("the default");
        assert!(check_bwrap_place(&apart.join("bwrap"), &[]).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_bubblewrap_named_without_a_folder_is_not_asked_anything() {
        // A bare name would be found through PATH. Whatever `bwrap` there is on this machine's PATH, the answer
        // is the refusal, and it is given before any program is run.
        for bare in ["bwrap", "bin/bwrap", "./bwrap"] {
            let said = Caps::read(Path::new(bare), &[])
                .expect_err("refused")
                .to_string();
            assert!(
                said.contains("must be named by an absolute path"),
                "{bare}: {said}"
            );
            assert!(describe(Path::new(bare), &[], None).is_err());
        }
    }

    #[test]
    fn the_help_text_decides_what_is_used_and_a_bubblewrap_too_old_is_refused() {
        assert_eq!(Caps::from_help(&help(&[])), Ok(Caps::default()));
        assert_eq!(
            Caps::from_help(&help(&["--bind-fd", "--json-status-fd"])),
            Ok(Caps {
                bind_fd: true,
                disable_userns: false,
                json_status_fd: true
            })
        );
        // An option that is only mentioned inside another line's text is not listed.
        let mention = format!("{}    --other     see also --disable-userns\n", help(&[]));
        assert_eq!(
            Caps::from_help(&mention).map(|c| c.disable_userns),
            Ok(false)
        );
        let old: String = help(&[])
            .lines()
            .filter(|l| !l.contains("--clearenv") && !l.contains("--chmod"))
            .map(|l| format!("{l}\n"))
            .collect();
        assert_eq!(Caps::from_help(&old), Err(vec!["--chmod", "--clearenv"]));
        assert!(Caps::from_help("this is not bubblewrap").is_err());
        assert_eq!(
            Caps::from_names("bind-fd,disable-userns").expect("names"),
            Caps {
                bind_fd: true,
                disable_userns: true,
                json_status_fd: false
            }
        );
        assert!(Caps::from_names("bind-fd,everything").is_err());
        let gone = Caps::read(Path::new("/nonexistent/bwrap"), &[]).expect_err("no such program");
        assert!(gone.to_string().contains("cannot be run"), "got: {gone}");
    }

    #[test]
    fn folders_are_bound_by_handle_where_bubblewrap_can_and_by_path_where_it_cannot() {
        let base = scratch("bind");
        let (work, login) = (base.join("work"), base.join("login"));
        std::fs::create_dir(&work).expect("a folder");
        std::fs::create_dir(&login).expect("a folder");
        let mut s = spec(&work);
        s.login_dir = Some(login.clone());
        let (w, l) = (
            work.to_string_lossy().into_owned(),
            login.to_string_lossy().into_owned(),
        );
        let by_path = list(&s, &["/bin/true"], &fds(), &Caps::default()).expect("a list");
        assert!(by_path
            .windows(3)
            .any(|x| x == ["--bind", w.as_str(), w.as_str()]));
        assert!(by_path
            .windows(3)
            .any(|x| x == ["--bind", l.as_str(), l.as_str()]));
        assert!(!by_path.iter().any(|a| a == "--bind-fd"));
        let can = Caps {
            bind_fd: true,
            ..Caps::default()
        };
        let by_handle = list(&s, &["/bin/true"], &fds(), &can).expect("a list");
        assert!(by_handle
            .windows(3)
            .any(|x| x == ["--bind-fd", "20", w.as_str()]));
        assert!(by_handle
            .windows(3)
            .any(|x| x == ["--bind-fd", "21", l.as_str()]));
        assert!(
            !by_handle.windows(2).any(|x| x == ["--bind", w.as_str()]),
            "the work copy is not also bound by path"
        );
        let no_handle = Fds {
            work: None,
            ..fds()
        };
        assert!(why(list(&s, &["/bin/true"], &no_handle, &can)).contains("no open handle"));
    }

    #[test]
    fn user_namespaces_are_forbidden_and_the_status_recorded_where_bubblewrap_can() {
        let work = scratch("caps");
        let all = Caps {
            bind_fd: true,
            disable_userns: true,
            json_status_fd: true,
        };
        let with_status = Fds {
            status: Some(22),
            ..fds()
        };
        let argv = list(&spec(&work), &["/bin/true"], &with_status, &all).expect("a list");
        assert_eq!(
            &argv[1..4],
            ["--unshare-all", "--unshare-user", "--disable-userns"]
        );
        assert!(argv.windows(2).any(|x| x == ["--json-status-fd", "22"]));
        let none =
            list(&spec(&work), &["/bin/true"], &with_status, &Caps::default()).expect("a list");
        assert!(!none
            .iter()
            .any(|a| a == "--disable-userns" || a == "--json-status-fd"));
        let no_file = list(&spec(&work), &["/bin/true"], &fds(), &all).expect("a list");
        assert!(
            !no_file.iter().any(|a| a == "--json-status-fd"),
            "no status file was given"
        );
    }

    #[test]
    fn only_a_fence_with_no_relay_may_be_let_make_sandboxes_of_its_own() {
        let work = scratch("nested");
        let all = Caps {
            bind_fd: true,
            disable_userns: true,
            json_status_fd: true,
        };
        let nested = Spec {
            nested: true,
            ..spec(&work)
        };
        let argv = list(&nested, &["/bin/true"], &fds(), &all).expect("a list");
        assert!(
            !argv.iter().any(|a| a == "--disable-userns"),
            "a nested fence may make user namespaces"
        );
        for kept in [
            "--unshare-all",
            "--die-with-parent",
            "--new-session",
            "--cap-drop",
        ] {
            assert!(argv.iter().any(|a| a == kept), "{kept} stays");
        }
        let plain = list(&spec(&work), &["/bin/true"], &fds(), &all).expect("a list");
        assert!(
            plain.iter().any(|a| a == "--disable-userns"),
            "and no other fence may"
        );
        let with_relay = Spec {
            relay: Some(Relay {
                dir: work.clone(),
                name: "relay.sock".into(),
            }),
            ..nested.clone()
        };
        assert!(why(list(&with_relay, &["/bin/true"], &fds(), &all)).contains("no relay"));
        assert!(nested.to_options().iter().any(|o| o == "--nested"));
        assert!(!spec(&work).to_options().iter().any(|o| o == "--nested"));
    }

    /// The exception for Claude Code: named, with the network, and only where the settings that hold its commands in
    /// its own sandbox are shown. It takes nothing else out of the fence.
    #[test]
    fn claude_code_alone_may_make_sandboxes_beside_a_relay_and_only_behind_its_settings() {
        let work = scratch("claude-commands");
        let base = scratch("claude-commands-sock");
        let _sock = UnixListener::bind(base.join("relay.sock")).expect("a socket");
        let all = Caps {
            bind_fd: true,
            disable_userns: true,
            json_status_fd: true,
        };
        let agent = Spec {
            relay: Some(Relay {
                dir: base.to_path_buf(),
                name: "relay.sock".into(),
            }),
            extra_ro_binds: vec![("/usr/share".into(), CLAUDE_SETTINGS_DIR.into())],
            ..spec(&work)
        };
        let claude = Spec {
            claude_commands: true,
            ..agent.clone()
        };
        let plain = list(&agent, &["/bin/true"], &fds(), &all).expect("a list");
        let argv = list(&claude, &["/bin/true"], &fds(), &all).expect("a list");
        let without: Vec<_> = plain
            .iter()
            .filter(|a| *a != "--disable-userns")
            .cloned()
            .collect();
        assert_eq!(plain.len(), argv.len() + 1, "any other agent keeps it");
        assert_eq!(argv, without, "and nothing else differs");
        assert!(argv.iter().any(|a| a == "--unshare-user"));
        // On a bubblewrap without the switch the argument lists are the same; the list of system calls differs.
        assert_eq!(
            list(&claude, &["/bin/true"], &fds(), &Caps::default()).expect("a list"),
            list(&agent, &["/bin/true"], &fds(), &Caps::default()).expect("a list")
        );
        for elsewhere in ["/etc", "/etc/claude-code/more", "/opt/claude-code"] {
            let no_wall = Spec {
                extra_ro_binds: vec![("/usr/share".into(), elsewhere.into())],
                ..claude.clone()
            };
            assert!(
                why(list(&no_wall, &["/bin/true"], &fds(), &all)).contains("managed settings"),
                "{elsewhere}"
            );
        }
        let both = Spec {
            nested: true,
            relay: None,
            ..claude.clone()
        };
        assert!(why(list(&both, &["/bin/true"], &fds(), &all)).contains("not both"));
        assert!(claude.to_options().iter().any(|o| o == "--claude-commands"));
        // What the session's report says of each.
        assert!(namespaces_line(&all, Some(&agent)).ends_with(": yes"));
        assert!(namespaces_line(&all, None).ends_with(": yes"));
        // Whose settings are shown is not the fence's to know, so it promises nothing of what they hold.
        let line = namespaces_line(&all, Some(&claude));
        assert!(
            line.contains(": no (left out for Claude Code alone")
                && line.contains("is up to the settings shown at /etc/claude-code"),
            "{line}"
        );
        // On a bubblewrap without the switch the list of system calls keeps any other agent from it.
        assert!(namespaces_line(&Caps::default(), Some(&claude)).contains(": no (left out"));
        assert!(namespaces_line(&Caps::default(), Some(&agent)).contains(": yes (by the list"));
        // The opening hangs on the two options, each its own, and on nothing else.
        assert_eq!(agent.opening(), Opening::None);
        assert_eq!(claude.opening(), Opening::ClaudeCommands);
        let check = Spec {
            nested: true,
            ..spec(&work)
        };
        assert_eq!(check.opening(), Opening::NestedCheck);
        for caps in [Caps::default(), all] {
            assert!(namespaces_line(&caps, Some(&check)).contains(": no (this project's check"));
        }
    }

    #[test]
    fn a_work_copy_reached_through_a_link_is_refused() {
        let base = scratch("link");
        let real = base.join("real");
        std::fs::create_dir(&real).expect("a folder");
        let link = base.join("link");
        std::os::unix::fs::symlink(&real, &link).expect("a link");
        let err = why(list(&spec(&link), &["/bin/true"], &fds(), &Caps::default()));
        assert!(err.contains("must not be a symlink"), "got: {err}");
        let through = link.join("..").join("link");
        let err = validate_real_dir(&through, "work_copy").expect_err("still a link");
        assert!(err.to_string().contains("symlink"), "got: {err}");
        let missing = validate_real_dir(&base.join("nope"), "work_copy").expect_err("missing");
        assert!(
            missing.to_string().contains("does not exist"),
            "got: {missing}"
        );
        assert!(
            open_checked_dir(&link, "work_copy").is_err(),
            "nor is it opened"
        );
        assert!(open_checked_dir(&real, "work_copy").is_ok());
    }

    #[test]
    fn nothing_is_bound_from_or_onto_a_place_the_fenced_program_can_write() {
        let base = scratch("layout");
        let work = base.join("work");
        std::fs::create_dir_all(work.join("login")).expect("folders");
        std::fs::create_dir(base.join("login")).expect("a folder");
        let w = work.to_string_lossy().into_owned();
        let none = Caps::default();
        let refusal = |change: &dyn Fn(&mut Spec)| {
            let mut s = spec(&work);
            change(&mut s);
            why(list(&s, &["/bin/true"], &fds(), &none))
        };
        assert!(refusal(&|s| s.login_dir = Some(work.join("login"))).contains("inside one another"));
        assert!(refusal(&|s| {
            s.work_copy = work.join("login");
            s.login_dir = Some(work.clone())
        })
        .contains("inside one another"));
        assert!(refusal(&|s| s.login_dir = Some(work.clone())).contains("inside one another"));
        assert!(
            refusal(&|s| s.extra_ro_binds = vec![("/opt/x".into(), format!("{w}/tools"))])
                .contains("destination must not be inside work_copy")
        );
        assert!(
            refusal(&|s| s.extra_ro_binds = vec![(format!("{w}/x"), "/opt/x".into())])
                .contains("source must not be inside work_copy")
        );
        assert!(refusal(&|s| {
            s.login_dir = Some(base.join("login"));
            s.extra_ro_binds = vec![(format!("{}/login/x", base.display()), "/opt/x".into())]
        })
        .contains("source must not be inside login_dir"));
        assert!(refusal(
            &|s| s.extra_ro_binds = vec![("/opt/x".into(), base.to_string_lossy().into_owned())]
        )
        .contains("on or above work_copy"));
        for untidy in ["opt/x", "/opt/../x", "/opt//x", "/opt/x/", "/opt/./x"] {
            assert!(
                refusal(&|s| s.extra_ro_binds = vec![("/opt/x".into(), untidy.into())])
                    .contains("absolute path with no"),
                "{untidy}"
            );
        }
        let mut fine = spec(&work);
        fine.login_dir = Some(base.join("login"));
        fine.extra_ro_binds = vec![("/opt/tool".into(), "/opt/tool".into())];
        assert!(list(&fine, &["/bin/true"], &fds(), &none).is_ok());
        assert!(refusal(&|s| s.status_file = Some(work.join("status")))
            .contains("status file must not be inside work_copy"));
        assert!(refusal(&|s| s.status_file = Some("status".into()))
            .contains("status file must be named by an absolute path"));
        let mut elsewhere = spec(&work);
        elsewhere.bwrap = Some("bwrap".into());
        assert!(why(list(&elsewhere, &["/bin/true"], &fds(), &none)).contains("absolute path"));
    }

    #[test]
    fn the_relay_socket_must_be_a_socket_with_a_plain_name_outside_the_writable_folders() {
        let base = scratch("relay");
        let (work, socks) = (base.join("work"), base.join("s"));
        std::fs::create_dir_all(work.join("s")).expect("folders");
        std::fs::create_dir(&socks).expect("a folder");
        let _listener = UnixListener::bind(socks.join("relay.sock")).expect("a socket");
        let _inner = UnixListener::bind(work.join("s").join("relay.sock")).expect("a socket");
        std::fs::write(socks.join("file"), b"x").expect("a file");
        std::os::unix::fs::symlink(socks.join("relay.sock"), socks.join("link")).expect("a link");
        let none = Caps::default();
        let with = |dir: &Path, name: &str| {
            let mut s = spec(&work);
            s.relay = Some(Relay {
                dir: dir.to_path_buf(),
                name: name.into(),
            });
            list(&s, &["/bin/true"], &fds(), &none)
        };
        let ok = with(&socks, "relay.sock").expect("a list");
        assert!(ok
            .windows(3)
            .any(|x| x == ["--bind", "relay.sock", SANDBOX_EGRESS_SOCK]));
        for name in [
            "",
            ".",
            "..",
            "a/relay.sock",
            "../s/relay.sock",
            "/etc/passwd",
        ] {
            assert!(
                why(with(&socks, name)).contains("plain file name"),
                "{name:?}"
            );
        }
        assert!(why(with(&socks, "missing.sock")).contains("is not there"));
        assert!(why(with(&socks, "file")).contains("is not a socket"));
        assert!(
            why(with(&socks, "link")).contains("is not a socket"),
            "a link to a socket is not one"
        );
        assert!(why(with(&work.join("s"), "relay.sock")).contains("inside one another"));
        assert!(
            why(with(&base, "relay.sock")).contains("inside one another"),
            "above the work copy"
        );
    }

    #[test]
    fn the_bridge_needs_a_relay_and_wraps_the_command() {
        let base = scratch("bridge");
        let (work, socks) = (base.join("work"), base.join("s"));
        std::fs::create_dir(&work).expect("a folder");
        std::fs::create_dir(&socks).expect("a folder");
        let _listener = UnixListener::bind(socks.join("relay.sock")).expect("a socket");
        let mut s = spec(&work);
        s.socat_bridge = true;
        assert!(list(&s, &["/bin/true"], &fds(), &Caps::default()).is_err());
        s.relay = Some(Relay {
            dir: socks.clone(),
            name: "relay.sock".into(),
        });
        assert_eq!(s.launch_dir().expect("tidied"), socks);
        let argv = list(&s, &["node", "agent.js"], &fds(), &Caps::default()).expect("a list");
        let n = argv.len();
        assert_eq!(&argv[n - 6..n - 4], ["/bin/sh", "-c"]);
        assert_eq!(&argv[n - 3..], ["_", "node", "agent.js"]);
        assert!(argv
            .windows(3)
            .any(|w| w == ["--setenv", "HTTP_PROXY", SANDBOX_PROXY_URL]));
        // The second port is listened on only when it is asked for.
        assert_eq!(argv[n - 4], SOCAT_WRAPPER);
        assert!(!argv[n - 4].contains("8081"));
        s.workroom_port = true;
        let argv = list(&s, &["node", "agent.js"], &fds(), &Caps::default()).expect("a list");
        assert_eq!(argv[n - 4], SOCAT_WRAPPER_WORKROOM);
        assert!(argv[n - 4].contains("TCP-LISTEN:8081,bind=127.0.0.1"));
        s.socat_bridge = false;
        assert!(
            why(list(&s, &["/bin/true"], &fds(), &Caps::default())).contains("needs the bridge")
        );
    }

    #[test]
    fn a_scope_comes_first_with_its_limits() {
        let work = scratch("scope");
        let mut s = spec(&work);
        s.scope = Some(Scope {
            unit: Some("workroom-test.scope".into()),
            ..Scope::default()
        });
        assert_eq!(s.launch_dir().expect("tidied"), work);
        let argv = list(&s, &["/bin/true"], &fds(), &Caps::default()).expect("a list");
        assert_eq!(
            &argv[..12],
            [
                SYSTEMD_RUN,
                "--user",
                "--scope",
                "--quiet",
                "--unit=workroom-test.scope",
                "-p",
                "MemoryMax=512M",
                "-p",
                "MemorySwapMax=0",
                "-p",
                "TasksMax=128",
                "--"
            ]
        );
        assert_eq!(argv[12], DEFAULT_BWRAP);
    }
}
