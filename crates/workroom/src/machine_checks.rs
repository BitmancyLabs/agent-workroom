//! Whether this machine can run agents, whatever the settings: its programs, a sandbox really started, a sandbox inside
//! a sandbox as Claude Code starts one for each command, and the fix for each failure. `workroom start` runs
//! [`machine`] and will not start while one of its checks fails.
//!
//! It changes nothing and runs nothing as another user: a fix that needs `sudo` is printed for a person to run.

use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use fence::bwrap::{Caps, DEFAULT_BWRAP, SYSTEMD_RUN};
use fence::session::{Outcome, Session, Start, SYSTEMCTL};
use fence::Backend;
use worktree::wait::{wait_bounded, Drain, Waited};

use crate::ask::first_line;
use crate::checks::{check, Check, Status};
use crate::settings::{self, Settings};

/// The programs and files the checks look at. Always the system's own: the fence runs these by their paths and
/// never looks on PATH. A test names stand-ins.
pub struct Places {
    pub git: PathBuf,
    pub bwrap: PathBuf,
    /// The bubblewrap Claude Code finds inside its sandbox, where the system's own `/usr` is shown.
    pub inner_bwrap: PathBuf,
    /// Inside the sandbox only the system's own `/usr` is shown, so this is the one the bridge to the proxy uses.
    pub socat: PathBuf,
    pub systemctl: PathBuf,
    pub systemd_run: PathBuf,
    pub userns_switch: PathBuf,
    /// Where the sandbox trial makes its folder. Not under /tmp: the sandbox puts an empty /tmp of its own.
    pub trial_base: PathBuf,
    /// How long the trial of a sandbox, and of a sandbox in a sandbox, may take. `workroom start` waits for both
    /// before it serves the page.
    pub sandbox_limit: Duration,
    pub commands_limit: Duration,
}

impl Places {
    pub fn system() -> Places {
        Places {
            git: "/usr/bin/git".into(),
            bwrap: DEFAULT_BWRAP.into(),
            inner_bwrap: DEFAULT_BWRAP.into(),
            socat: "/usr/bin/socat".into(),
            systemctl: SYSTEMCTL.into(),
            systemd_run: SYSTEMD_RUN.into(),
            userns_switch: "/proc/sys/kernel/apparmor_restrict_unprivileged_userns".into(),
            trial_base: std::env::var_os("TMPDIR")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute() && !p.starts_with("/tmp"))
                .unwrap_or_else(|| PathBuf::from("/var/tmp")),
            sandbox_limit: Duration::from_secs(30),
            commands_limit: Duration::from_secs(10),
        }
    }
}

/// Which package tool this Linux uses, from `/etc/os-release`.
fn package_tool() -> Option<&'static str> {
    let text = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let field = |name: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(&format!("{name}=")))
            .map(|v| v.trim_matches('"').to_string())
            .unwrap_or_default()
    };
    let ids = format!("{} {}", field("ID"), field("ID_LIKE"));
    let has = |w: &str| ids.split_whitespace().any(|x| x == w);
    if has("debian") || has("ubuntu") {
        Some("sudo apt-get install")
    } else if has("fedora") || has("rhel") || has("centos") {
        Some("sudo dnf install")
    } else if has("arch") {
        Some("sudo pacman -S")
    } else if has("suse") || has("opensuse") {
        Some("sudo zypper install")
    } else if has("alpine") {
        Some("sudo apk add")
    } else {
        None
    }
}

fn install_line(package: &str) -> String {
    match package_tool() {
        Some(tool) => format!("{tool} {package}"),
        None => format!("install the package `{package}` with your system's package manager"),
    }
}

/// The AppArmor profile that lets only the system's bubblewrap make user namespaces. Ubuntu documents this way of
/// lifting its restriction for one program; it lasts across reboots.
pub const BWRAP_PROFILE: &str = "abi <abi/4.0>,
include <tunables/global>

profile bwrap /usr/bin/bwrap flags=(unconfined) {
  userns,
  include if exists <local/bwrap>
}
";

/// Is Ubuntu's restriction on unprivileged user namespaces switched on?
fn userns_restricted(switch: &Path) -> bool {
    std::fs::read_to_string(switch).is_ok_and(|t| t.trim() == "1")
}

/// The fixes for a bubblewrap that cannot make a user namespace while the restriction is on: the narrow one first.
fn apparmor_fix() -> Vec<String> {
    let mut lines = vec![
        "Ubuntu's AppArmor restriction on user namespaces is on, and bubblewrap needs one."
            .to_string(),
        "The narrow fix lets only /usr/bin/bwrap make them, and lasts across reboots:".to_string(),
        "  sudo tee /etc/apparmor.d/bwrap > /dev/null <<'EOF'".to_string(),
    ];
    lines.extend(BWRAP_PROFILE.lines().map(|l| format!("  {l}")));
    lines.push("  EOF".to_string());
    lines.push("  sudo systemctl reload apparmor".to_string());
    lines.push("The broad fix lets every program make them, until the next reboot:".to_string());
    lines.push("  sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0".to_string());
    lines.push(
        "More: https://ubuntu.com/blog/ubuntu-23-10-restricted-unprivileged-user-namespaces"
            .to_string(),
    );
    lines
}

/// Why a trial did not come to its end.
#[derive(Debug)]
enum Failed {
    /// What was said of it.
    Said(String),
    /// It ran past its limit and was ended. That says nothing about how it would have come out.
    TooLong,
}

impl From<String> for Failed {
    fn from(why: String) -> Failed {
        Failed::Said(why)
    }
}

/// Start a fenced `true`, with no network, as a task's agent would be started, and say how it ended.
fn sandbox_trial(fence_bin: &Path, at: &Places) -> Result<(), Failed> {
    let argv = ["/usr/bin/true".into()];
    trial(fence_bin, at, &argv, false, &mut String::new())
}

/// What a trial starts in a sandbox like Claude Code's: say which AppArmor profile holds a program there (nothing
/// where there is none), then start a small sandbox, with the kinds of namespace Claude Code uses for a command. `$1` is
/// the bubblewrap to start.
const INNER_TRIAL: &str = "cat /proc/self/attr/current 2>/dev/null; exec \"$1\" --new-session --die-with-parent \
     --unshare-user --unshare-pid --unshare-net --ro-bind / / --dev /dev --proc /proc -- /usr/bin/true";

/// Start a small sandbox inside a sandbox made as Claude Code's is, and say how it ended. The first answer is the
/// AppArmor profile a program in Claude Code's sandbox runs under, when there is one.
fn inner_trial(fence_bin: &Path, at: &Places) -> (String, Result<(), Failed>) {
    let argv = [
        "/bin/sh".into(),
        "-c".into(),
        INNER_TRIAL.into(),
        "sh".into(),
        at.inner_bwrap.clone().into(),
    ];
    let mut printed = String::new();
    let ended = trial(fence_bin, at, &argv, true, &mut printed);
    (printed, ended)
}

/// End `root` and everything it started, and wait until all of it is gone, at most a few seconds. `root` is a child of
/// this process that was not waited for yet.
fn end_tree(root: u32) {
    // Held still first, so that nothing starts anything new while the list of them is read and gone through.
    let _ = fence::pause::hold(root, Duration::from_secs(1));
    let all = fence::pause::tree(root);
    for pid in &all {
        if let Some(pid) = i32::try_from(*pid)
            .ok()
            .and_then(rustix::process::Pid::from_raw)
        {
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
        }
    }
    // One that has ended, and that its parent has not asked after yet, has no words left.
    let runs =
        |pid: &u32| std::fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|c| !c.is_empty());
    let until = Instant::now() + Duration::from_secs(2);
    while all.iter().any(runs) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Run `argv` in a sandbox of its own, with no network, and say how it ended; what it printed goes to `printed`.
/// `claude` starts the sandbox as Claude Code's. One that runs past its limit (`Places`) is ended, with everything it
/// started. Its folder is gone either way.
fn trial(
    fence_bin: &Path,
    at: &Places,
    argv: &[std::ffi::OsString],
    claude: bool,
    printed: &mut String,
) -> Result<(), Failed> {
    let base = at.trial_base.as_path();
    let limit = if claude {
        at.commands_limit
    } else {
        at.sandbox_limit
    };
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = base.join(format!("workroom-doctor-{}-{n}", std::process::id()));
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&dir)
        .map_err(|e| {
            format!(
                "cannot make a folder for the trial in {}: {e}",
                base.display()
            )
        })?;
    let dir = std::fs::canonicalize(&dir).map_err(|e| e.to_string())?;
    let result = (|| {
        // The session's folder must be empty at its start, so it is one of its own beside the settings folder.
        let (own, settings) = (dir.join("session"), dir.join("settings"));
        for folder in [&own, &settings] {
            crate::fsutil::private_dir(folder)?;
        }
        let mut start = Start::new(Backend::Bwrap, "doctor", &own, fence_bin);
        start.bwrap = Some(at.bwrap.clone());
        if claude {
            // The fence makes this exception only where Claude Code's settings are shown. The trial starts no Claude
            // Code, so an empty folder stands for them.
            start.claude_commands = true;
            start.ro_binds = vec![(
                settings.to_string_lossy().into_owned(),
                agent::wall::FENCED_SETTINGS_DIR.to_string(),
            )];
        }
        let mut session = Session::start(start).map_err(|e| e.to_string())?;
        let mut run = session.command(argv).map_err(|e| e.to_string())?;
        let mut child = run
            .command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("the fence program could not be started: {e}"))?;
        let stdout = Drain::start(child.stdout.take(), crate::ask::MAX_ANSWER);
        let stderr = Drain::start(child.stderr.take(), crate::ask::MAX_ANSWER);
        let waited = wait_bounded(&mut child, limit, None, |child| end_tree(child.id()))
            .map_err(|e| e.to_string())?;
        let Waited::Ended(status) = waited else {
            let _ = session.discard();
            return Err(Failed::TooLong);
        };
        let text = |out: Drain| out.text(Duration::from_secs(1)).trim().to_string();
        *printed = text(stdout);
        let said = text(stderr);
        let outcome = session.outcome(&run, status);
        let _ = session.discard();
        let why = match outcome {
            Outcome::Program(0) => return Ok(()),
            Outcome::Program(code) => format!("the fenced program ended with {code}: {said}"),
            Outcome::Fence(why) if said.is_empty() => why,
            Outcome::Fence(why) => format!("{why}: {said}"),
            Outcome::Killed(sig) => format!("the sandbox was ended by signal {sig}"),
            Outcome::Unrecorded(code) => format!("the sandbox ended with {code}: {said}"),
        };
        Err(Failed::Said(why))
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// The name of the check that Claude Code's commands can run ([`commands_check`]).
const COMMANDS: &str = "commands";

/// The agents new work may run, as far as [`commands_check`] asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OnOffer {
    NoClaude,
    ClaudeAlone,
    /// Claude Code, and another agent whose program is here.
    ClaudeAndOthers,
}

/// Who may new work run as: the agent every project runs, a project's own, or one a task may choose? Only those whose
/// program is found count. Settings that cannot be read are told by the other checks.
fn on_offer(settings: &Settings, user_home: Option<&Path>, data: &Path) -> OnOffer {
    let Ok(agents) = settings::Agents::of(settings, user_home, data) else {
        return OnOffer::NoClaude;
    };
    let (claude, others): (Vec<_>, Vec<_>) = std::iter::once(&agents.every)
        .chain(agents.projects.values())
        .chain(agents.choices.values())
        .filter(|a| a.program_found())
        .partition(|a| a.kind == agent::kinds::AgentKind::Claude);
    match (claude.is_empty(), others.is_empty()) {
        (true, _) => OnOffer::NoClaude,
        (false, true) => OnOffer::ClaudeAlone,
        (false, false) => OnOffer::ClaudeAndOthers,
    }
}

/// Can Claude Code run commands here? None where it is not on offer. Asked only once the first kind of sandbox is
/// known to start.
pub fn commands_check(
    fence_bin: &Path,
    at: &Places,
    settings: &Settings,
    user_home: Option<&Path>,
    data: &Path,
) -> Option<Check> {
    match on_offer(settings, user_home, data) {
        OnOffer::NoClaude => None,
        OnOffer::ClaudeAlone => Some(claude_commands(fence_bin, at, Status::Fail)),
        OnOffer::ClaudeAndOthers => Some(claude_commands(fence_bin, at, Status::Warn)),
    }
}

/// The check that says Claude Code cannot run commands here, or that this could not be found out
/// ([`commands_unknown`]), where there is one that does.
pub fn commands_problem(checks: &[Check]) -> Option<&Check> {
    checks
        .iter()
        .find(|c| c.name == COMMANDS && c.status != Status::Pass)
}

/// How the check begins when its trial took too long. The page tells it from a failure by this too (`Setup.tsx`).
const UNKNOWN: &str =
    "Workroom could not find out whether Claude Code can run commands on this computer";

/// Does what [`commands_problem`] found say only that the trial took too long?
pub fn commands_unknown(problem: &Check) -> bool {
    problem.words.starts_with(UNKNOWN)
}

/// Claude Code starts a sandbox for each command, inside the one Workroom starts it in, so a sandbox is started in a
/// sandbox. `cannot` is the status when none starts: a failure where nothing but Claude Code could do the work, a
/// warning where another agent can. A trial that takes too long proves nothing, and is a warning always.
fn claude_commands(fence_bin: &Path, at: &Places, cannot: Status) -> Check {
    let (profile, ended) = inner_trial(fence_bin, at);
    match ended {
        Err(Failed::TooLong) => check(
            COMMANDS,
            Status::Warn,
            format!(
                "{UNKNOWN}: the trial of a small sandbox inside a sandbox took longer than {} seconds",
                at.commands_limit.as_secs()
            ),
            vec![
                "The computer may be very busy, or its disk slow. `workroom doctor` tries it again.".into(),
                "If every command Claude Code tries in a task fails, or never ends, this is likely why.".into(),
            ],
        ),
        Ok(()) => check(
            COMMANDS,
            Status::Pass,
            "Claude Code can run commands: a small sandbox started inside its sandbox",
            vec![],
        ),
        Err(Failed::Said(why)) => check(
            COMMANDS,
            cannot,
            format!(
                "Claude Code can't run commands on this computer. It puts each command in a small sandbox inside its \
                 own, and that sandbox could not start: {why}"
            ),
            commands_fix(&profile, &why, userns_restricted(&at.userns_switch)),
        ),
    }
}

/// The name of the check that an agent's own memory is kept from its commands ([`memory_read_check`]).
const MEMORY: &str = "agent-memory";

/// The non-Claude agent kinds new work may run, by their names, whose program is here. The memory-read gap is theirs
/// alone: Claude Code puts each command in a process namespace of its own, so a command of its cannot reach the agent
/// program's memory, but another agent runs its commands beside itself.
fn others_on_offer(
    settings: &Settings,
    user_home: Option<&Path>,
    data: &Path,
) -> Vec<&'static str> {
    let Ok(agents) = settings::Agents::of(settings, user_home, data) else {
        return Vec::new();
    };
    let mut names: Vec<&'static str> = std::iter::once(&agents.every)
        .chain(agents.projects.values())
        .chain(agents.choices.values())
        .filter(|a| a.program_found())
        .map(|a| a.kind)
        .filter(|k| *k != agent::kinds::AgentKind::Claude)
        .map(agent::kinds::AgentKind::name)
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// How this computer's `kernel.yama.ptrace_scope` stands for one program reading the memory of another of the same
/// user. The one reader of that setting, shared with the Sandbox tab's line in `engine::session`.
#[derive(Clone, Copy)]
pub(crate) enum PtraceGuard {
    /// `0`: any program of the same user may read another's memory.
    Open,
    /// `1` or more: the kernel forbids it between unrelated processes.
    Closed(u8),
    /// No such file: this kernel has no Yama rule, so nothing restricts it and there is no sysctl to set.
    Absent,
    /// Present but could not be read or made sense of.
    Unreadable,
}

/// Read `kernel.yama.ptrace_scope` once, telling the open, closed, absent and unreadable cases apart.
pub(crate) fn ptrace_guard() -> PtraceGuard {
    match std::fs::read_to_string("/proc/sys/kernel/yama/ptrace_scope") {
        Ok(s) => match s.trim().parse::<u8>() {
            Ok(0) => PtraceGuard::Open,
            Ok(n) => PtraceGuard::Closed(n),
            Err(_) => PtraceGuard::Unreadable,
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => PtraceGuard::Absent,
        Err(_) => PtraceGuard::Unreadable,
    }
}

impl PtraceGuard {
    /// The scope as the Sandbox tab's line shows it: `Some("0")` or `Some("2")`, or `None` ("not known") where there is
    /// no readable value.
    pub(crate) fn scope_text(self) -> Option<String> {
        match self {
            PtraceGuard::Open => Some("0".into()),
            PtraceGuard::Closed(n) => Some(n.to_string()),
            PtraceGuard::Absent | PtraceGuard::Unreadable => None,
        }
    }
}

/// `names` as a phrase: "A", "A and B", "A, B and C".
fn names_phrase(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => one.to_string(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

/// A warning where an agent other than Claude Code may run in a sandbox and this computer lets one program read the
/// memory of another of the same user: such an agent's command could read the agent's sign-in out of the agent
/// program's memory. The person is shown the one kernel setting that closes it, where the kernel has that setting.
/// None where only Claude Code is on offer (the namespace keeps its commands off its memory) or the kernel already
/// forbids it. Only a warning: Workroom does not change the host setting, and nothing on main closes it from inside
/// the sandbox yet.
pub fn memory_read_check(
    settings: &Settings,
    user_home: Option<&Path>,
    data: &Path,
) -> Option<Check> {
    let others = others_on_offer(settings, user_home, data);
    memory_read_decision(&others, ptrace_guard())
        .map(|(words, fix)| check(MEMORY, Status::Warn, words, fix))
}

/// Whether to warn about the memory-read gap, and the words and fix if so: a warning only where a non-Claude agent is
/// on offer (`others`) and the kernel does not already forbid one program reading another's memory. The three open
/// cases are told apart so the fix fits: the setting is 0 (the sysctl below closes it), the kernel has no such setting
/// at all (nothing to set — say so, with no sysctl line), or it could not be read. Pure, so the wording of each is
/// tested (`tests`).
fn memory_read_decision(others: &[&str], guard: PtraceGuard) -> Option<(String, Vec<String>)> {
    if others.is_empty() {
        return None;
    }
    let lead = match guard {
        PtraceGuard::Closed(_) => return None,
        PtraceGuard::Open => {
            "This computer lets a program read the memory of another of the same user \
             (kernel.yama.ptrace_scope is 0)."
                .to_string()
        }
        PtraceGuard::Absent => {
            "This computer's kernel has no kernel.yama.ptrace_scope setting, so nothing stops a \
             program reading the memory of another of the same user."
                .to_string()
        }
        PtraceGuard::Unreadable => {
            "This computer may let a program read the memory of another of the same user \
             (kernel.yama.ptrace_scope could not be read)."
                .to_string()
        }
    };
    let words = format!(
        "{lead} In a sandbox, a command run by {} could read that agent's sign-in out of the agent program's memory; \
         Claude Code is not affected, because it runs each command in a namespace of its own. Without a sandbox an \
         agent already runs with your full access, so this setting is not what guards it there.",
        names_phrase(others)
    );
    let fix = match guard {
        PtraceGuard::Absent => vec![
            "This kernel has no kernel.yama.ptrace_scope control, so there is nothing to set to close it here; a \
             kernel with Yama (most Linux kernels have it) restricts this."
                .into(),
        ],
        _ => vec![
            "Close it for every agent that runs in a sandbox on this computer, until the next restart:".into(),
            "  sudo sysctl kernel.yama.ptrace_scope=1".into(),
            "To keep it across restarts, add `kernel.yama.ptrace_scope = 1` to a file in /etc/sysctl.d/.".into(),
        ],
    };
    Some((words, fix))
}

/// What to do when no sandbox starts inside Claude Code's: `profile` is the AppArmor profile that held the trial, `why`
/// what it said, and `restricted` whether Ubuntu's restriction on user namespaces is on. It goes by what stopped the
/// trial. That the restriction is on is no sign by itself: it stays on after the fix Workroom recommends for it, a
/// profile that lets bubblewrap alone past it.
fn commands_fix(profile: &str, why: &str, restricted: bool) -> Vec<String> {
    // The kernel's ENOSPC, as bubblewrap says it from 0.8.0 on, and before. AppArmor never answers so.
    let too_few = why.contains("_namespaces exceeded") || why.contains("No space left on device");
    let refused = ["ermission", "not permitted"]
        .iter()
        .any(|w| why.contains(w));
    // The restriction holds only a program with no profile of its own ("unconfined"), or one it has put under its own
    // profile. A program under any other name, such as "bwrap (unconfined)" after the fix, is past it.
    let held_by_restriction = restricted
        && refused
        && (profile == "unconfined" || profile.starts_with("unprivileged_userns"));
    let mut lines = Vec::new();
    if too_few {
        lines.push(
            "This computer, or the container Workroom runs in, allows too few namespaces. See how many:"
                .to_string(),
        );
        lines.push("  sysctl user.max_user_namespaces user.max_pid_namespaces user.max_net_namespaces user.max_mnt_namespaces".to_string());
        lines.push(
            "0 or a small number is the cause. To allow more, until the next restart:".to_string(),
        );
        lines.push("  sudo sysctl -w user.max_user_namespaces=10000".to_string());
    } else if profile.contains("unpriv_bwrap") {
        lines.extend([
            "Ubuntu's own AppArmor profile for bubblewrap (bwrap-userns-restrict) is on. It lets a sandbox start, but no".to_string(),
            "second one inside it. To turn that profile off, also after a restart:".to_string(),
            "  sudo mkdir -p /etc/apparmor.d/disable".to_string(),
            "  sudo ln -s /etc/apparmor.d/bwrap-userns-restrict /etc/apparmor.d/disable/".to_string(),
            "  sudo apparmor_parser -R /etc/apparmor.d/bwrap-userns-restrict".to_string(),
            "This is for every program that uses bubblewrap here, such as Flatpak: what they start is then held by their".to_string(),
            "own sandbox alone. Others report that it helps; Workroom has not tried it.".to_string(),
        ]);
        if restricted {
            lines.push("Then, so that bubblewrap can still start:".to_string());
            lines.extend(apparmor_fix());
        }
    } else if held_by_restriction {
        lines.extend(apparmor_fix());
    } else {
        lines.push(
            "If Workroom runs in a container, the container may forbid a sandbox inside a sandbox: try Workroom outside it."
                .to_string(),
        );
    }
    lines.push(
        "Until then Claude Code can read and write files in a task, but every command it tries fails. Other agents are not affected."
            .to_string(),
    );
    lines
}

/// The checks of the machine: what every agent needs, whatever the settings. `fence_bin` is the sandbox program.
pub fn machine(fence_bin: &Path, at: &Places) -> Vec<Check> {
    let mut out = vec![linux_check(), git_check(at)];
    let (bubblewrap, have_bwrap) = bubblewrap_check(at);
    out.push(bubblewrap);
    out.push(sandbox_check(fence_bin, at, have_bwrap));
    out.push(socat_check(at));
    out.push(systemd_check(at));
    out
}

/// The same, by the settings: where the person lets some work run with no sandbox, what only a sandbox needs is a
/// warning and not a stop, so that Workroom starts on a computer that can make none.
pub fn machine_as_set(fence_bin: &Path, at: &Places, settings: &Settings) -> Vec<Check> {
    let off = crate::orgs::sandbox_off_here(settings.sandbox_off());
    as_chosen(machine(fence_bin, at), off.open().is_some())
}

fn as_chosen(mut checks: Vec<Check>, some_open: bool) -> Vec<Check> {
    for c in &mut checks {
        if c.status != Status::Fail || !["bubblewrap", "sandbox", "socat"].contains(&c.name) {
            continue;
        }
        if some_open {
            c.status = Status::Warn;
            c.fix.push(
                "You turned the sandbox off for some work, and that runs. Whatever still needs one does not start."
                    .into(),
            );
        } else if c.name == "bubblewrap" {
            c.fix.push(
                "If this computer can't have it, agents can work without a sandbox, as you and with all you can reach:"
                    .into(),
            );
            c.fix.push(
                "workroom config set sandbox.off attended && workroom config set agent.sandbox off"
                    .into(),
            );
        }
    }
    checks
}

fn linux_check() -> Check {
    if cfg!(target_os = "linux") {
        let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
        check(
            "linux",
            Status::Pass,
            format!("Linux, kernel {}", kernel.trim()),
            vec![],
        )
    } else {
        check(
            "linux",
            Status::Fail,
            "this is not Linux: the sandbox is built on Linux namespaces",
            vec![],
        )
    }
}

fn git_check(at: &Places) -> Check {
    match first_line(&at.git, &["--version"], Duration::from_secs(10)) {
        Ok(v) => check("git", Status::Pass, v, vec![]),
        Err(e) => check(
            "git",
            Status::Fail,
            format!("{} cannot be run: {e}", at.git.display()),
            vec![install_line("git")],
        ),
    }
}

/// With the check, whether there is a bubblewrap to try a sandbox with.
fn bubblewrap_check(at: &Places) -> (Check, bool) {
    let bwrap = at.bwrap.as_path();
    match Caps::read(bwrap, &[]) {
        Ok(caps) => {
            let version =
                first_line(bwrap, &["--version"], Duration::from_secs(10)).unwrap_or_default();
            let found = if caps.disable_userns {
                check("bubblewrap", Status::Pass, version, vec![])
            } else {
                check(
                    "bubblewrap",
                    Status::Warn,
                    format!("{version}: it has no lock of its own on new user namespaces (0.8.0 and later do); Workroom's list of refused system calls keeps sandboxed programs from making them"),
                    vec!["Not a gap any more, and not a stop. A newer bubblewrap adds a second lock.".into()],
                )
            };
            (found, true)
        }
        Err(_) if !bwrap.exists() => {
            let missing = check(
                "bubblewrap",
                Status::Fail,
                format!(
                    "bubblewrap is not installed ({} is missing)",
                    bwrap.display()
                ),
                vec![install_line("bubblewrap")],
            );
            (missing, false)
        }
        Err(e) => {
            let unusable = check(
                "bubblewrap",
                Status::Fail,
                e.to_string(),
                vec![install_line("bubblewrap")],
            );
            (unusable, false)
        }
    }
}

/// A sandbox is really started, where its two programs are there.
fn sandbox_check(fence_bin: &Path, at: &Places, have_bwrap: bool) -> Check {
    if !fence_bin.is_file() {
        check(
            "sandbox",
            Status::Fail,
            format!("the sandbox program is missing: {}", fence_bin.display()),
            vec![
                "workroom-fence must be in the same folder as workroom. An install puts both there (scripts/install.sh);".into(),
                "a build from source makes both: cargo build --workspace".into(),
            ],
        )
    } else if !have_bwrap {
        check(
            "sandbox",
            Status::Fail,
            "not tried: bubblewrap is needed first",
            vec![],
        )
    } else {
        match sandbox_trial(fence_bin, at) {
            Ok(()) => check(
                "sandbox",
                Status::Pass,
                "a sandboxed program started and ended",
                vec![],
            ),
            Err(Failed::TooLong) => check(
                "sandbox",
                Status::Fail,
                format!(
                    "a sandboxed program took too long: it had not started and ended after {} seconds",
                    at.sandbox_limit.as_secs()
                ),
                vec!["The computer may be very busy, or its disk slow: try again in a moment.".into()],
            ),
            Err(Failed::Said(why)) => check(
                "sandbox",
                Status::Fail,
                format!("a sandboxed program could not start: {why}"),
                if userns_restricted(&at.userns_switch) {
                    apparmor_fix()
                } else {
                    vec![]
                },
            ),
        }
    }
}

fn socat_check(at: &Places) -> Check {
    if at.socat.is_file() {
        let v = Command::new(&at.socat)
            .arg("-V")
            .stdin(Stdio::null())
            .output()
            .ok()
            .and_then(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .find_map(|l| l.split_once("socat version").map(|(_, v)| v))
                    .map(|v| format!("socat {}", v.split(" on ").next().unwrap_or("").trim()))
            })
            .unwrap_or_else(|| "socat".into());
        check("socat", Status::Pass, v, vec![])
    } else {
        check(
            "socat",
            Status::Fail,
            format!(
                "socat is not installed ({} is missing): an agent's one way to the network needs it",
                at.socat.display()
            ),
            vec![install_line("socat")],
        )
    }
}

fn systemd_check(at: &Places) -> Check {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").is_some();
    if !runtime || !at.systemd_run.exists() {
        check(
            "systemd",
            Status::Warn,
            "no systemd user session: agents run without a scope of their own, so no memory or process limit holds them",
            vec!["Log in through a session that starts systemd's user manager (a desktop or an SSH login).".into()],
        )
    } else {
        match first_line(&at.systemctl, &["--user", "is-system-running"], Duration::from_secs(10)) {
            Ok(state) => check("systemd", Status::Pass, format!("systemd user manager: {state}"), vec![]),
            // `degraded` and others end with a non-zero code but still answer.
            Err(state) if ["degraded", "starting", "maintenance"].contains(&state.as_str()) => {
                check("systemd", Status::Pass, format!("systemd user manager: {state}"), vec![])
            }
            Err(e) => check(
                "systemd",
                Status::Fail,
                format!("XDG_RUNTIME_DIR is set but the systemd user manager does not answer ({e}): agents would be started in scopes that cannot be made"),
                vec![
                    "Log in again so the user manager starts, or keep it running:".into(),
                    "  sudo loginctl enable-linger $USER".into(),
                ],
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::{blocking, render};
    use crate::test_script::script;

    #[test]
    fn a_list_of_names_reads_as_a_phrase() {
        assert_eq!(names_phrase(&[]), "");
        assert_eq!(names_phrase(&["Pi"]), "Pi");
        assert_eq!(
            names_phrase(&["GitHub Copilot CLI", "Pi"]),
            "GitHub Copilot CLI and Pi"
        );
        assert_eq!(
            names_phrase(&["Antigravity CLI", "GitHub Copilot CLI", "Pi"]),
            "Antigravity CLI, GitHub Copilot CLI and Pi",
        );
    }

    #[test]
    fn the_memory_gap_warns_only_for_a_non_claude_agent_on_an_open_kernel() {
        // No non-Claude agent: no warning, whatever the kernel.
        assert!(memory_read_decision(&[], PtraceGuard::Open).is_none());
        // The kernel already forbids it: no warning, even with another agent.
        assert!(memory_read_decision(&["Pi"], PtraceGuard::Closed(1)).is_none());
        assert!(memory_read_decision(&["Pi"], PtraceGuard::Closed(2)).is_none());
        // Open kernel and another agent: a warning that names the agent, the setting and the fix, and scopes the
        // claim to a sandbox (without one the agent already has full reach).
        let (words, fix) =
            memory_read_decision(&["GitHub Copilot CLI"], PtraceGuard::Open).unwrap();
        assert!(words.contains("ptrace_scope is 0"), "{words}");
        assert!(words.contains("GitHub Copilot CLI"), "{words}");
        assert!(words.contains("Claude Code is not affected"), "{words}");
        assert!(words.contains("In a sandbox"), "{words}");
        assert!(words.contains("Without a sandbox"), "{words}");
        assert!(
            fix.iter().any(|l| l.contains("kernel.yama.ptrace_scope=1")),
            "{fix:?}"
        );
        // The kernel has no such setting: still a warning, but no sysctl line to run (it would fail to stat the file).
        let (absent, afix) = memory_read_decision(&["Pi"], PtraceGuard::Absent).unwrap();
        assert!(
            absent.contains("no kernel.yama.ptrace_scope setting"),
            "{absent}"
        );
        assert!(
            !afix.iter().any(|l| l.contains("sysctl")),
            "the absent case must give no sysctl line: {afix:?}"
        );
        // The setting could not be read: still a warning, worded so.
        let (unknown, _) = memory_read_decision(&["Pi"], PtraceGuard::Unreadable).unwrap();
        assert!(unknown.contains("could not be read"), "{unknown}");
    }

    #[test]
    fn the_narrow_fix_comes_first_and_names_the_system_bubblewrap() {
        let fix = apparmor_fix().join("\n");
        let narrow = fix.find("/etc/apparmor.d/bwrap").unwrap();
        let broad = fix.find("sysctl").unwrap();
        assert!(narrow < broad, "{fix}");
        assert!(fix.contains("profile bwrap /usr/bin/bwrap"), "{fix}");
        assert!(
            !fix.contains("sudo -n"),
            "the program never runs sudo itself: {fix}"
        );
    }

    fn scratch(name: &str) -> testdir::TestDir {
        testdir::TestDir::new("workroom-doctor-test", name)
    }

    fn find<'a>(checks: &'a [Check], name: &str) -> &'a Check {
        checks.iter().find(|c| c.name == name).unwrap()
    }

    #[test]
    fn a_machine_without_bubblewrap_socat_or_git_is_told_what_to_install() {
        let dir = scratch("missing");
        let at = Places {
            git: dir.join("git"),
            bwrap: dir.join("bwrap"),
            socat: dir.join("socat"),
            ..Places::system()
        };
        let checks = machine(&dir.join("workroom-fence"), &at);
        for name in ["git", "bubblewrap", "socat", "sandbox"] {
            assert_eq!(
                find(&checks, name).status,
                Status::Fail,
                "{name}: {}",
                render(&checks)
            );
        }
        let text = render(&checks);
        assert!(text.contains("bubblewrap is not installed"), "{text}");
        assert!(
            text.contains("bubblewrap") && text.contains("socat") && text.contains("git"),
            "{text}"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Where the person turned the sandbox off for some work, a computer that can make none is no reason not to start; where
    /// they did not, it is, and the check names that choice. Nothing else is let off.
    #[test]
    fn a_missing_sandbox_stops_nobody_who_turned_it_off() {
        let failing = |names: &[&'static str]| -> Vec<Check> {
            names
                .iter()
                .map(|name| check(name, Status::Fail, "missing", vec![]))
                .collect()
        };
        let all = ["linux", "git", "bubblewrap", "sandbox", "socat"];
        let kept = as_chosen(failing(&all), false);
        assert_eq!(crate::checks::blocking(&kept), all.len());
        assert!(kept[2].fix.join("\n").contains("agent.sandbox off"));
        let off = as_chosen(failing(&all), true);
        let still: Vec<&str> = off
            .iter()
            .filter(|c| c.status == Status::Fail)
            .map(|c| c.name)
            .collect();
        assert_eq!(still, ["linux", "git"]);
    }

    /// A bubblewrap that says what it offers, then hangs with another program below it, stands for one that never comes
    /// to its end. Both trials say so in plain words, and nothing of them is left.
    #[test]
    fn a_trial_that_hangs_is_ended_and_said_and_leaves_nothing() {
        let fence = fence_bin_for_tests();
        if !fence.is_file() {
            return;
        }
        let dir = scratch("hangs");
        let help: String = fence::bwrap::NEEDED
            .iter()
            .map(|o| format!("{o}\n"))
            .collect();
        let pids = dir.join("pids");
        script(
            &dir.join("bwrap"),
            &format!(
                "case \"$1\" in --help) printf '%s' '{help}'; exit 0;; --version) echo 'bubblewrap 0.9.0'; exit 0;; esac\n\
                 sleep 300 & echo $$ $! >> '{}'; wait",
                pids.display()
            ),
        );
        // With Ubuntu's restriction on, whose fix a trial that only took too long is not told.
        std::fs::write(dir.join("switch"), "1\n").unwrap();
        std::fs::create_dir(dir.join("trials")).unwrap();
        let at = Places {
            bwrap: dir.join("bwrap"),
            userns_switch: dir.join("switch"),
            trial_base: dir.join("trials"),
            sandbox_limit: Duration::from_secs(2),
            commands_limit: Duration::from_secs(1),
            ..Places::system()
        };
        let began = Instant::now();
        let checks = machine(&fence, &at);
        let sandbox = find(&checks, "sandbox");
        assert_eq!(sandbox.status, Status::Fail, "{sandbox:?}");
        assert!(
            sandbox.words.contains("took too long") && sandbox.words.contains("after 2 seconds"),
            "{sandbox:?}"
        );
        assert!(!sandbox.fix.join("\n").contains("AppArmor"), "{sandbox:?}");
        // Where a failure would block, too long is still no failure: it proves nothing.
        let commands = claude_commands(&fence, &at, Status::Fail);
        assert_eq!(commands.status, Status::Warn, "{commands:?}");
        assert!(
            commands.words.starts_with("Workroom could not find out")
                && commands.words.contains("longer than 1 seconds")
                && !commands.words.contains("can't"),
            "{commands:?}"
        );
        let told = std::slice::from_ref(&commands);
        assert_eq!(blocking(told), 0);
        assert!(commands_problem(told).is_some_and(commands_unknown));
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "{:?}",
            began.elapsed()
        );
        let started = std::fs::read_to_string(&pids).unwrap();
        let started: Vec<_> = started.split_whitespace().collect();
        assert_eq!(started.len(), 4, "two of each trial: {started:?}");
        for pid in started {
            let left = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
            assert!(left.is_empty(), "{pid}: {}", String::from_utf8_lossy(&left));
        }
        assert_eq!(std::fs::read_dir(dir.join("trials")).unwrap().count(), 0);
    }

    #[test]
    fn a_bubblewrap_that_cannot_make_a_namespace_under_the_restriction_gets_the_apparmor_fix() {
        let dir = scratch("userns");
        // It offers every option the profile needs, then fails as Ubuntu's restriction makes it fail.
        let help: String = fence::bwrap::NEEDED
            .iter()
            .map(|o| format!("{o}\n"))
            .collect();
        script(
            &dir.join("bwrap"),
            &format!(
                "case \"$1\" in --help) printf '%s' '{help}'; exit 0;; --version) echo 'bubblewrap 0.9.0'; exit 0;; esac\n\
                 echo 'bwrap: setting up uid map: Permission denied' >&2; exit 1\n"
            ),
        );
        std::fs::write(dir.join("switch"), "1\n").unwrap();
        let at = Places {
            bwrap: dir.join("bwrap"),
            userns_switch: dir.join("switch"),
            // The trial's folder goes in this test's own scratch folder, so the test does not need /var/tmp (a
            // task's check sandbox has none).
            trial_base: dir.to_path_buf(),
            ..Places::system()
        };
        let fence = fence_bin_for_tests();
        let checks = machine(&fence, &at);
        let sandbox = find(&checks, "sandbox");
        if fence.is_file() {
            assert_eq!(sandbox.status, Status::Fail, "{}", render(&checks));
            assert!(sandbox.words.contains("uid map"), "{}", sandbox.words);
            assert!(
                sandbox.fix.join("\n").contains("/etc/apparmor.d/bwrap"),
                "{:?}",
                sandbox.fix
            );
        }
        // Without the restriction the failure is told, with no AppArmor advice.
        std::fs::write(dir.join("switch"), "0\n").unwrap();
        let checks = machine(&fence, &at);
        assert!(find(&checks, "sandbox").fix.is_empty() || !fence.is_file());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A sandbox is really started in a sandbox. Where the inner one cannot start, the check fails in plain words, so
    /// doctor does not say that nothing blocks Workroom.
    #[test]
    fn claude_codes_commands_are_tried_and_a_failure_blocks_with_words_and_a_fix() {
        let fence = fence_bin_for_tests();
        if !fence.is_file() {
            return;
        }
        let dir = scratch("commands");
        std::fs::write(dir.join("switch"), "0\n").unwrap();
        let mut at = Places {
            userns_switch: dir.join("switch"),
            trial_base: dir.to_path_buf(),
            ..Places::system()
        };
        let works = claude_commands(&fence, &at, Status::Fail);
        assert_eq!(works.status, Status::Pass, "{works:?}");
        at.inner_bwrap = "/usr/bin/false".into();
        // Where another agent can work it is a warning, and no list of checks loses sight of it.
        let warns = claude_commands(&fence, &at, Status::Warn);
        assert_eq!(warns.status, Status::Warn);
        assert_eq!(blocking(std::slice::from_ref(&warns)), 0);
        assert!(commands_problem(&[warns]).is_some());
        assert!(commands_problem(&[works]).is_none());
        // With Ubuntu's restriction on, which did not stop this trial, the advice is not the restriction's.
        std::fs::write(dir.join("switch"), "1\n").unwrap();
        let fails = claude_commands(&fence, &at, Status::Fail);
        assert!(
            !fails.fix.join("\n").contains("AppArmor"),
            "{:?}",
            fails.fix
        );
        assert!(
            fails
                .words
                .starts_with("Claude Code can't run commands on this computer."),
            "{fails:?}"
        );
        assert!(!fails.fix.is_empty(), "{fails:?}");
        assert_eq!(blocking(&[fails]), 1);
        assert_eq!(
            std::fs::read_dir(&*dir).unwrap().count(),
            1,
            "the trials' folders are gone"
        );
    }

    #[test]
    fn the_fix_for_claude_codes_commands_goes_by_what_stopped_them() {
        let said = |profile: &str, why: &str, restricted| {
            commands_fix(profile, why, restricted).join("\n")
        };
        // Ubuntu's own profile: as a program in a sandbox it holds reads its own profile.
        let own = said("bwrap//&unpriv_bwrap (enforce)", "No permissions", false);
        assert!(
            own.contains("apparmor_parser -R /etc/apparmor.d/bwrap-userns-restrict"),
            "{own}"
        );
        assert!(!own.contains("profile bwrap /usr/bin/bwrap"), "{own}");
        // With the restriction on too, turning the profile off alone would leave bubblewrap with no way to start.
        let both = said("bwrap//&unpriv_bwrap (enforce)", "No permissions", true);
        assert!(
            both.find("apparmor_parser -R").unwrap()
                < both.find("profile bwrap /usr/bin/bwrap").unwrap(),
            "{both}"
        );
        let denied = "bwrap: setting up uid map: Permission denied";
        let restricted = said("unconfined", denied, true);
        assert!(
            restricted.contains("profile bwrap /usr/bin/bwrap")
                && !restricted.contains("bwrap-userns-restrict"),
            "{restricted}"
        );
        // The restriction stays on after that fix, as on every Ubuntu 24.04 that followed it. Then it is not what
        // stopped the trial, and doing the fix again would not help: too few namespaces, whatever the profile, in the
        // words of a bubblewrap from 0.8.0 on and of one before.
        let mut all = vec![own, both, restricted];
        for profile in [
            "",
            "unconfined",
            "bwrap (unconfined)",
            "bwrap//&unpriv_bwrap (enforce)",
        ] {
            for why in [
                "bwrap: Creating new namespace failed: nesting depth or /proc/sys/user/max_*_namespaces exceeded (ENOSPC)",
                "bwrap: Creating new namespace failed: No space left on device",
            ] {
                let few = said(profile, why, true);
                assert!(
                    few.contains("user.max_user_namespaces") && !few.contains("apparmor"),
                    "{profile}: {few}"
                );
                assert_eq!(few, said(profile, why, false));
                all.push(few);
            }
        }
        // A container that forbids it, by its own profile or without one, and a failure that is no refusal at all.
        for (profile, why) in [
            ("bwrap (unconfined)", denied),
            ("docker-default (enforce)", denied),
            ("", denied),
            ("unconfined", "the fenced program ended with 1"),
        ] {
            let contained = said(profile, why, true);
            assert!(
                contained.contains("try Workroom outside it") && !contained.contains("apparmor"),
                "{profile}: {contained}"
            );
            all.push(contained);
        }
        for fix in all {
            assert!(fix.contains("Other agents are not affected"), "{fix}");
        }
    }

    #[test]
    fn claude_codes_commands_are_tried_where_it_is_on_offer_and_block_where_it_is_alone() {
        let dir = scratch("on-offer");
        let file = dir.join("config.toml");
        let asked = |text: &str| {
            std::fs::write(&file, text).unwrap();
            let s = Settings::load_from(Some(file.clone())).unwrap();
            on_offer(&s, None, &dir.join("data"))
        };
        let other = "[agent]\nkind = \"copilot\"\nprogram = \"/bin/sh\"\nlogin_file = \"none\"\n";
        let claude = other.replace("copilot", "claude");
        assert_eq!(asked(other), OnOffer::NoClaude);
        assert_eq!(asked(&claude), OnOffer::ClaudeAlone);
        assert_eq!(
            asked(&format!(
                "{other}\n[projects.\"/srv/x\"]\nagent.kind = \"claude\"\nagent.program = \"/bin/sh\"\n"
            )),
            OnOffer::ClaudeAndOthers
        );
        let local = |kind: &str| {
            format!(
                "kinds = \"local\"\n\n[accounts.local]\nkind = \"{kind}\"\nbase_url = \"http://127.0.0.1:8010\"\nmodel = \"qwen\"\n"
            )
        };
        let same = |kind: &str| local(kind) + "program = \"/bin/sh\"\n";
        assert_eq!(
            asked(&format!("{other}{}", same("claude"))),
            OnOffer::ClaudeAndOthers
        );
        // Claude Code twice is still Claude Code alone; the model itself, with no agent program, is another agent.
        assert_eq!(
            asked(&format!("{claude}{}", same("claude"))),
            OnOffer::ClaudeAlone
        );
        assert_eq!(
            asked(&format!("{claude}{}", local("model"))),
            OnOffer::ClaudeAndOthers
        );
        // A program that is named and not here makes the settings unusable, and the check of the agent program fails.
        assert_eq!(
            asked(&format!(
                "{claude}\n[projects.\"/srv/x\"]\nagent.kind = \"copilot\"\nagent.program = \"/nonexistent/copilot\"\n"
            )),
            OnOffer::NoClaude
        );
    }

    /// The sandbox program cargo built beside the test binary, when it is there.
    fn fence_bin_for_tests() -> PathBuf {
        let exe = std::env::current_exe().unwrap();
        exe.parent()
            .and_then(Path::parent)
            .map(|d| d.join("workroom-fence"))
            .unwrap_or_default()
    }
}
