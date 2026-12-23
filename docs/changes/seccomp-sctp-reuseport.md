- The list of system calls a sandbox may make now refuses two more things that reach parts of the kernel nothing an
  agent does needs, each lately the subject of a kernel use-after-free: making an SCTP socket (by its protocol, or by
  asking for `SOCK_SEQPACKET` on an internet family, which also makes one; through `socket` or `socketpair`;
  CVE-2026-64564), and attaching a BPF program to a reuseport group through `setsockopt` (`SO_ATTACH_REUSEPORT_CBPF` or
  its eBPF twin; CVE-2026-52910). Ordinary sockets and socket options, `SO_REUSEPORT` among them, are untouched, so
  servers go on as before. The sandbox now refuses these two faults whether or not the host's kernel is patched.
