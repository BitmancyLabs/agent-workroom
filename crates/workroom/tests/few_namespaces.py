#!/usr/bin/python3
"""Runs `workroom` where one sandbox can start and none inside it: so Claude Code cannot run a command there, and any
other agent works. It is the kernel's own refusal, so a real failure, on any bubblewrap.

  few_namespaces.py WORDS...      as `workroom WORDS...`; the program is named in FEW_NAMESPACES_OF

It is one file that can stand in for the program itself, as the page tests start it. The kernel lets user namespaces lie
in one another about 32 deep, and answers one more with ENOSPC, as it does where a machine allows too few of them. So the
program is started as deep as one sandbox still starts. (A limit on their number would do too, but one that has ended is
counted a moment longer, and then the first sandbox fails now and then.) How deep this machine's programs lie already, and
how many a sandbox takes, differs: the depth is looked for with `workroom doctor`."""
import ctypes, json, os, signal, subprocess, sys

PROGRAM = os.path.realpath(os.environ["FEW_NAMESPACES_OF"])
NEWUSER = 0x10000000


def go_deeper(most):
    """Enter a user namespace in a user namespace, `most` times or as often as the kernel allows; how often it was."""
    libc, uid, gid = ctypes.CDLL(None, use_errno=True), os.getuid(), os.getgid()
    for n in range(most):
        if libc.unshare(NEWUSER) != 0:
            return n
        for name, text in (("setgroups", "deny"), ("uid_map", f"{uid} {uid} 1"), ("gid_map", f"{gid} {gid} 1")):
            with open(f"/proc/self/{name}", "w") as f:
                f.write(text)
    return most


def at(depth, *words):
    """Words that run this file at a depth. The first namespace is bubblewrap's: a system may let it alone make one."""
    return ["/usr/bin/bwrap", "--die-with-parent", "--unshare-user", "--dev-bind", "/", "/", "--",
            "/usr/bin/python3", os.path.realpath(__file__), "--at", str(depth), *words]


def run(argv):
    """Run bubblewrap's words to their end, and end as the program did. A signal sent to this process goes to the program
    itself: bubblewrap stays beside it and passes none on, so ending bubblewrap alone would leave the program running."""
    read, write = os.pipe()
    bwrap = subprocess.Popen([argv[0], "--info-fd", str(write), *argv[1:]], pass_fds=[write])
    os.close(write)
    with os.fdopen(read) as info:
        program = json.load(info)["child-pid"]

    def pass_on(number, _):
        try:
            os.kill(program, number)
        except ProcessLookupError:
            pass

    for number in (signal.SIGTERM, signal.SIGINT):
        signal.signal(number, pass_on)
    code = bwrap.wait()
    sys.exit(code if code >= 0 else 128 - code)


def end_with_parent():
    """Should this process's parent end first, killed or not, this process is sent SIGTERM, and so is what it becomes. So
    a test that is killed takes this file's run with it, that takes bubblewrap (--die-with-parent), and that the
    program, with the signal a person's stop sends."""
    PR_SET_PDEATHSIG, parent = 1, os.getppid()
    ctypes.CDLL(None).prctl(PR_SET_PDEATHSIG, signal.SIGTERM, 0, 0, 0)
    if os.getppid() != parent:
        sys.exit("few_namespaces: ended before the program was started")


def main():
    if sys.argv[1:2] == ["--at"]:
        reached = go_deeper(int(sys.argv[2]))
        if not sys.argv[3:]:
            print(reached)
            return
        end_with_parent()
        os.execv(PROGRAM, [PROGRAM, *sys.argv[3:]])
    end_with_parent()
    deepest = int(subprocess.run(at(99), check=True, stdout=subprocess.PIPE, text=True).stdout)
    for depth in range(deepest, max(deepest - 6, -1), -1):
        r = subprocess.run(at(depth, "doctor", "--json"), stdin=subprocess.DEVNULL, capture_output=True, text=True)
        try:
            checks = {c["name"]: c["status"] for c in json.loads(r.stdout)["checks"]}
        except ValueError:
            sys.exit(f"few_namespaces: workroom doctor gave no checks: {r.stdout[-300:]} {r.stderr[-300:]}")
        if checks.get("sandbox") == "pass":
            run(at(depth, *sys.argv[1:]))
    sys.exit(f"few_namespaces: no sandbox started, up to {deepest} deep")


if __name__ == "__main__":
    main()
