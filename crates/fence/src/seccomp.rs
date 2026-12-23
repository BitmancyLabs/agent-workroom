//! The list of system calls a sandbox may make. The kernel is shared with the whole computer, so a fault in a rarely
//! used part of it could let a program out of its sandbox; what ordinary programs never call is refused here, by a
//! filter (seccomp) that the kernel asks at every call.
//!
//! **The base** is Docker's default list, `moby/profiles` `seccomp/v0.3.0` (`seccomp/docker.rs`), as it stands for a
//! container with no added rights: a list of what is allowed. Every other call is refused with Docker's error
//! (`EPERM`, "Operation not permitted"), so a program that tries `io_uring` or `perf_event_open` can go on another way.
//! Two answers are "no such call" (`ENOSYS`) instead:
//! - `clone3`, as in Docker's list: its flags lie in memory, where a filter cannot look. The C library then uses `clone`
//! - a call newer than every call the list knows, as Docker's own runtime answers, so that a program falls back as it
//!   does on an older kernel
//!
//! **What differs from Docker's list:**
//! - looser: `personality` may turn off address randomising (`ADDR_NO_RANDOMIZE`), which `gdb`, `setarch -R` and
//!   ThreadSanitizer do. It changes the calling program alone
//! - stricter: no 32-bit program. Docker's list allows them. Their calls have other numbers, so the list below would say
//!   nothing about them. A program that calls the kernel by another table than this machine's 64-bit one (32-bit x86,
//!   32-bit ARM, x32) is ended by the kernel at that call, with signal 31, "Bad system call"
//!
//! **The openings** ([`Opening`]) are for the two sandboxes in which bubblewrap runs again. They add the calls that
//! needs, and nothing else: all the rest of the list holds there too.
//!
//! What it does not do: it sees a call's number and its plain arguments, not what a pointer leads to, and it says nothing
//! of faults in the calls that every program needs.

use std::io;

mod docker;

/// The base in a few words, for a person.
pub const BASE: &str = "Docker's default list, moby/profiles seccomp/v0.3.0";

/// What a sandbox may do beyond the list, for a sandbox made inside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opening {
    /// Nothing: no new namespaces of any kind, no mounts.
    None,
    /// Claude Code's own command sandbox (`bwrap::Spec::claude_commands`): namespaces, and the mounts it is made of.
    ClaudeCommands,
    /// A project's check that the person let make sandboxes (`bwrap::Spec::nested`): the same, and what other sandboxes
    /// than Claude Code's use: a browser's changes its root folder, bubblewrap can enter a namespace that is there
    /// (`--userns`) and name a host (`--hostname`).
    NestedCheck,
}

/// The kinds of machine there is a table for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Machine {
    X86_64,
    Arm64,
}

impl Machine {
    /// The machine this program was built for.
    fn native() -> Result<Machine, String> {
        if cfg!(target_arch = "x86_64") {
            Ok(Machine::X86_64)
        } else if cfg!(target_arch = "aarch64") {
            Ok(Machine::Arm64)
        } else {
            Err(format!(
                "there is no list of system calls for this kind of machine ({}), only for x86-64 and arm64",
                std::env::consts::ARCH
            ))
        }
    }

    /// The kernel's name for this machine's 64-bit call table (`AUDIT_ARCH_*`).
    fn table(self) -> u32 {
        match self {
            Machine::X86_64 => 0xC000_003E,
            Machine::Arm64 => 0xC000_00B7,
        }
    }

    fn pick(self, x86_64: u32, arm64: u32) -> u32 {
        match self {
            Machine::X86_64 => x86_64,
            Machine::Arm64 => arm64,
        }
    }

    /// The numbers Docker's list allows whatever their arguments, on a kernel of this version, with an opening's.
    fn allowed(self, opening: Opening, kernel: (u32, u32)) -> Vec<u32> {
        let mut all: Vec<u32> = docker::ALLOWED
            .iter()
            .filter_map(|(_, x86_64, arm64)| match self {
                Machine::X86_64 => *x86_64,
                Machine::Arm64 => *arm64,
            })
            .collect();
        // ptrace, process_vm_readv, process_vm_writev: with a debugger's calls a program could get past a filter before
        // Linux 4.8, so Docker's list allows them from there on.
        if kernel >= (4, 8) {
            all.extend([
                self.pick(101, 117),
                self.pick(310, 270),
                self.pick(311, 271),
            ]);
        }
        if opening != Opening::None {
            // unshare, mount, umount2, pivot_root
            all.extend([
                self.pick(272, 97),
                self.pick(165, 40),
                self.pick(166, 39),
                self.pick(155, 41),
            ]);
        }
        if opening == Opening::NestedCheck {
            // chroot, setns, sethostname
            all.extend([self.pick(161, 51), self.pick(308, 268), self.pick(170, 161)]);
        }
        all.sort_unstable();
        all
    }
}

/// Every flag of `clone` that makes a namespace (`CLONE_NEW*`), in one number, as Docker's list has it.
const NEW_NAMESPACES: u32 = 0x7E02_0000;
/// The kinds of socket Docker's list allows, by the kernel's `AF_*` numbers. Left out are, among others, `AF_ALG` (38)
/// and `AF_VSOCK` (40).
const SOCKETS: [u32; 32] = [
    0, 1, 2, 7, 8, 9, 10, 13, 14, 15, 16, 17, 18, 21, 22, 24, 26, 27, 28, 29, 30, 31, 32, 33, 35,
    36, 39, 41, 42, 43, 44, 45,
];
/// What `personality` may be asked for: Docker's five, and `ADDR_NO_RANDOMIZE`, which is ours.
const PERSONALITIES: [u32; 6] = [0, 0x8, 0x2_0000, 0x2_0008, 0xFFFF_FFFF, 0x4_0000];

/// One step of a filter, as the kernel reads it (`struct sock_filter`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    code: u16,
    /// How many steps to pass over when a test holds, and when it does not.
    yes: u8,
    no: u8,
    value: u32,
}

// The operations used (`BPF_*`), and where in `struct seccomp_data` a call's parts are.
const LOAD: u16 = 0x20;
const EQUAL: u16 = 0x15;
const ABOVE: u16 = 0x25;
const AT_LEAST: u16 = 0x35;
const HAS_ANY: u16 = 0x45;
const ANSWER: u16 = 0x06;
const NUMBER: u32 = 0;
const TABLE: u32 = 4;
/// The lower half of the first argument, on machines that put the lower half first, as both kinds here do. The kernel
/// itself reads no more than that half of the arguments looked at here.
const FIRST_ARGUMENT: u32 = 16;

const ALLOW: u32 = 0x7FFF_0000;
const NOT_PERMITTED: u32 = 0x0005_0000 | 1;
const NO_SUCH_CALL: u32 = 0x0005_0000 | 38;
const END_THE_PROGRAM: u32 = 0x8000_0000;

fn step(code: u16, value: u32, yes: u8, no: u8) -> Step {
    Step {
        code,
        yes,
        no,
        value,
    }
}

fn answer(value: u32) -> Step {
    step(ANSWER, value, 0, 0)
}

/// The call `number` is allowed when its first argument is one of `values`, else not permitted.
fn only_with(number: u32, values: &[u32]) -> Vec<Step> {
    let n = values.len() as u8;
    let mut out = vec![
        step(EQUAL, number, 0, n + 3),
        step(LOAD, FIRST_ARGUMENT, 0, 0),
    ];
    out.extend((0..n).map(|i| step(EQUAL, values[usize::from(i)], n - i, 0)));
    out.extend([answer(NOT_PERMITTED), answer(ALLOW)]);
    out
}

/// The filter for one machine. Each block below ends with an answer or goes on to the next one.
fn steps(machine: Machine, opening: Opening, kernel: (u32, u32)) -> Vec<Step> {
    let mut out = vec![
        step(LOAD, TABLE, 0, 0),
        step(EQUAL, machine.table(), 1, 0),
        answer(END_THE_PROGRAM),
        step(LOAD, NUMBER, 0, 0),
    ];
    if machine == Machine::X86_64 {
        // x32 comes with the 64-bit table's name and a bit of its own in the number. -1 is no call at all: a debugger
        // sets it to have a call left out.
        out.extend([
            step(EQUAL, u32::MAX, 2, 0),
            step(AT_LEAST, 0x4000_0000, 0, 1),
            answer(END_THE_PROGRAM),
        ]);
    }
    let clone = machine.pick(56, 220);
    if opening == Opening::None {
        out.extend([
            step(EQUAL, clone, 0, 4),
            step(LOAD, FIRST_ARGUMENT, 0, 0),
            step(HAS_ANY, NEW_NAMESPACES, 0, 1),
            answer(NOT_PERMITTED),
            answer(ALLOW),
        ]);
    } else {
        out.extend([step(EQUAL, clone, 0, 1), answer(ALLOW)]);
    }
    const CLONE3: u32 = 435;
    out.extend([step(EQUAL, CLONE3, 0, 1), answer(NO_SUCH_CALL)]);
    out.extend(only_with(machine.pick(41, 198), &SOCKETS));
    out.extend(only_with(machine.pick(135, 92), &PERSONALITIES));

    // The rest goes by number alone: runs of numbers that follow one another, from the lowest.
    let allowed = machine.allowed(opening, kernel);
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for number in allowed {
        match runs.last_mut() {
            Some((_, last)) if number <= *last + 1 => *last = number,
            _ => runs.push((number, number)),
        }
    }
    let newest = runs.last().map_or(0, |(_, last)| *last);
    for (first, last) in runs {
        out.extend([
            step(ABOVE, last, 3, 0),
            step(AT_LEAST, first, 0, 1),
            answer(ALLOW),
            answer(NOT_PERMITTED),
        ]);
    }
    // A number above every run is above the newest call the list knows.
    debug_assert!(newest > CLONE3);
    out.push(answer(NO_SUCH_CALL));
    out
}

/// The version of the kernel that runs, as `(5, 15)`.
fn kernel() -> Result<(u32, u32), String> {
    let text = crate::sys::kernel_release();
    parse_version(&text).ok_or_else(|| format!("the kernel gives no version: {text:?}"))
}

fn parse_version(text: &str) -> Option<(u32, u32)> {
    let mut parts = text
        .split(|c: char| !c.is_ascii_digit())
        .map(|part| part.parse().ok());
    Some((parts.next()??, parts.next()??))
}

/// The filter for this machine and this kernel. An error is a refusal: nothing may start without it.
pub fn filter(opening: Opening) -> io::Result<Vec<Step>> {
    let made = Machine::native().and_then(|machine| Ok(steps(machine, opening, kernel()?)));
    made.map_err(|why| {
        io::Error::other(format!(
            "the list of refused system calls cannot be made: {why}"
        ))
    })
}

/// The same as the bytes bubblewrap's `--seccomp` reads.
pub fn filter_bytes(opening: Opening) -> io::Result<Vec<u8>> {
    let bytes = |s: Step| {
        let mut out = s.code.to_ne_bytes().to_vec();
        out.extend([s.yes, s.no]);
        out.extend(s.value.to_ne_bytes());
        out
    };
    Ok(filter(opening)?.into_iter().flat_map(bytes).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: (u32, u32) = (6, 8);
    const MACHINES: [Machine; 2] = [Machine::X86_64, Machine::Arm64];
    const OPENINGS: [Opening; 3] = [Opening::None, Opening::ClaudeCommands, Opening::NestedCheck];

    /// What the kernel does with a filter: go through its steps for one call.
    fn ask(filter: &[Step], table: u32, number: u32, first: u32) -> u32 {
        let (mut at, mut held) = (0, 0);
        loop {
            let s = filter[at];
            at += 1;
            let holds = match s.code {
                LOAD => {
                    held = match s.value {
                        NUMBER => number,
                        TABLE => table,
                        FIRST_ARGUMENT => first,
                        other => panic!("loads from {other}"),
                    };
                    continue;
                }
                ANSWER => return s.value,
                EQUAL => held == s.value,
                ABOVE => held > s.value,
                AT_LEAST => held >= s.value,
                HAS_ANY => held & s.value != 0,
                other => panic!("no such step: {other:#x}"),
            };
            at += usize::from(if holds { s.yes } else { s.no });
        }
    }

    /// The calls refused in every sandbox, by name with their numbers on each machine.
    const NEVER: [(&str, u32, u32); 21] = [
        ("io_uring_setup", 425, 425),
        ("io_uring_enter", 426, 426),
        ("io_uring_register", 427, 427),
        ("perf_event_open", 298, 241),
        ("bpf", 321, 280),
        ("userfaultfd", 323, 282),
        ("add_key", 248, 217),
        ("request_key", 249, 218),
        ("keyctl", 250, 219),
        ("kcmp", 312, 272),
        ("mbind", 237, 235),
        ("set_mempolicy", 238, 237),
        ("get_mempolicy", 239, 236),
        ("move_pages", 279, 239),
        ("fanotify_init", 300, 262),
        ("open_by_handle_at", 304, 265),
        ("fsopen", 430, 430),
        ("open_tree", 428, 428),
        ("move_mount", 429, 429),
        ("mount_setattr", 442, 442),
        ("kexec_load", 246, 104),
    ];

    #[test]
    fn what_is_not_on_the_list_is_refused_in_every_sandbox() {
        for machine in MACHINES {
            for opening in OPENINGS {
                let filter = steps(machine, opening, NOW);
                for (name, x86_64, arm64) in NEVER {
                    assert_eq!(
                        ask(&filter, machine.table(), machine.pick(x86_64, arm64), 0),
                        NOT_PERMITTED,
                        "{name} {machine:?} {opening:?}"
                    );
                }
                for (name, x86_64, arm64) in docker::ALLOWED {
                    let number = match machine {
                        Machine::X86_64 => x86_64,
                        Machine::Arm64 => arm64,
                    };
                    if let Some(number) = number {
                        assert_eq!(
                            ask(&filter, machine.table(), *number, 0),
                            ALLOW,
                            "{name} {machine:?} {opening:?}"
                        );
                    }
                }
                // A call newer than the list is one this kernel does not have, as far as a program can tell.
                for newer in [467, 500, 0x3FFF_FFFF, u32::MAX] {
                    assert_eq!(ask(&filter, machine.table(), newer, 0), NO_SUCH_CALL);
                }
            }
        }
    }

    #[test]
    fn a_program_that_calls_by_another_table_is_ended_whatever_it_calls() {
        // 32-bit x86, 32-bit ARM, 64-bit x86, 64-bit ARM.
        let tables = [0x4000_0003, 0x4000_0028, 0xC000_003E, 0xC000_00B7];
        for machine in MACHINES {
            for opening in OPENINGS {
                let filter = steps(machine, opening, NOW);
                for table in tables.into_iter().filter(|t| *t != machine.table()) {
                    for number in 0..500 {
                        assert_eq!(ask(&filter, table, number, 0), END_THE_PROGRAM);
                    }
                }
            }
        }
        // x32: the 64-bit table's name, and the number with a bit of its own.
        for opening in OPENINGS {
            let filter = steps(Machine::X86_64, opening, NOW);
            for number in 0..600 {
                assert_eq!(
                    ask(&filter, Machine::X86_64.table(), 0x4000_0000 | number, 0),
                    END_THE_PROGRAM
                );
            }
        }
    }

    #[test]
    fn new_namespaces_and_mounts_are_open_only_to_the_two_that_need_them() {
        for machine in MACHINES {
            let clone = machine.pick(56, 220);
            // unshare, mount, umount2, pivot_root; chroot, setns, sethostname
            let both =
                [(272, 97), (165, 40), (166, 39), (155, 41)].map(|(x, a)| machine.pick(x, a));
            let check = [(161, 51), (308, 268), (170, 161)].map(|(x, a)| machine.pick(x, a));
            let [none, claude, nested] = OPENINGS.map(|o| steps(machine, o, NOW));
            let told = |filter: &[Step], number, first| ask(filter, machine.table(), number, first);
            // Each kind of namespace: mount, cgroup, uts, ipc, user, pid, net. With the flags of a fork beside it.
            for bit in [17, 25, 26, 27, 28, 29, 30] {
                let flags = (1 << bit) | 0x0120_0011;
                assert_eq!(told(&none, clone, flags), NOT_PERMITTED, "bit {bit}");
                assert_eq!(told(&claude, clone, flags), ALLOW);
                assert_eq!(told(&nested, clone, flags), ALLOW);
            }
            // A plain fork and a thread, as the C library makes them.
            for flags in [0x0120_0011, 0x003D_0F00] {
                assert_eq!(told(&none, clone, flags), ALLOW);
            }
            for number in 0..600 {
                let plain = told(&none, number, 0);
                let (c, n) = (told(&claude, number, 0), told(&nested, number, 0));
                assert_eq!(c != plain, both.contains(&number), "{number}");
                assert_eq!(
                    n != plain,
                    both.contains(&number) || check.contains(&number),
                    "{number}"
                );
            }
            for filter in [&none, &claude, &nested] {
                assert_eq!(told(filter, 435, 0), NO_SUCH_CALL, "clone3");
            }
        }
    }

    #[test]
    fn sockets_and_personalities_go_by_their_first_argument() {
        for machine in MACHINES {
            let filter = steps(machine, Opening::None, NOW);
            let (socket, personality) = (machine.pick(41, 198), machine.pick(135, 92));
            // Unix, IPv4, IPv6, netlink, packet; then AF_ALG, AF_VSOCK and what is not known.
            for kind in [1, 2, 10, 16, 17, 45] {
                assert_eq!(ask(&filter, machine.table(), socket, kind), ALLOW);
            }
            for kind in [3, 5, 38, 40, 46, 1000] {
                assert_eq!(ask(&filter, machine.table(), socket, kind), NOT_PERMITTED);
            }
            // To ask what it is, and a debugger's "no randomising".
            for ok in [0xFFFF_FFFF, 0, 0x0004_0000] {
                assert_eq!(ask(&filter, machine.table(), personality, ok), ALLOW);
            }
            for no in [0x0040_0000, 0x0044_0000, 0x0010_0000] {
                assert_eq!(
                    ask(&filter, machine.table(), personality, no),
                    NOT_PERMITTED
                );
            }
        }
    }

    #[test]
    fn a_debuggers_calls_need_a_kernel_where_they_cannot_get_past_the_filter() {
        for machine in MACHINES {
            for (kernel, told) in [((4, 7), NOT_PERMITTED), ((4, 8), ALLOW), ((5, 1), ALLOW)] {
                let filter = steps(machine, Opening::None, kernel);
                let ptrace = machine.pick(101, 117);
                assert_eq!(ask(&filter, machine.table(), ptrace, 0), told);
            }
        }
        assert_eq!(parse_version("5.15.199-tegra\n"), Some((5, 15)));
        assert_eq!(parse_version("6.8"), Some((6, 8)));
        assert_eq!(parse_version("linux"), None);
    }

    #[test]
    fn the_filter_fits_where_it_is_handed_over() {
        for opening in OPENINGS {
            let bytes = filter_bytes(opening).expect("a filter for this machine");
            assert_eq!(bytes.len() % 8, 0);
            assert!(bytes.len() <= crate::sys::DATA_PIPE_MAX, "{}", bytes.len());
        }
    }
}
