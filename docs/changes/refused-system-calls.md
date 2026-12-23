- Every sandbox (an agent's, a check's, a setup's, a workflow command's) now refuses system calls that ordinary programs
  never make, so that a fault in a rarely used part of the kernel is harder to reach. The list is Docker's default one,
  `moby/profiles` `seccomp/v0.3.0`; no sandbox starts without it. New user namespaces are refused with every bubblewrap,
  also one older than 0.8.0; only Claude Code's own command sandbox and a check you let make sandboxes keep them, and a
  tool program (MCP server) that Claude Code starts does not. What stops working in a sandbox: profilers that read the
  kernel's counters (`perf`, `rr`), `io_uring` (most programs go on without it), choosing memory by processor
  (`numactl`), the kernel's key store (`keyctl`), and running 32-bit programs, which end with "Bad system call".
  Debuggers, builds, tests and browsers go on. `docs/architecture.md` has the whole list.
