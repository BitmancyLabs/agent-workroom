#!/usr/bin/env python3
"""Run the narrow AppArmor fix from `workroom doctor --json` and verify the sandbox check passes afterwards."""
import json, pathlib, subprocess, sys

SWITCH = pathlib.Path("/proc/sys/kernel/apparmor_restrict_unprivileged_userns")


def sandbox_check(program):
    r = subprocess.run([program, "doctor", "--json"], capture_output=True, text=True, timeout=60)
    try:
        checks = json.loads(r.stdout)["checks"]
    except (ValueError, KeyError, TypeError) as e:
        raise RuntimeError(f"workroom doctor --json unreadable (exit {r.returncode}): {e}\n{r.stderr}")
    for c in checks:
        if c.get("name") == "sandbox":
            return c
    raise RuntimeError("workroom doctor --json listed no sandbox check")


def narrow_fix_script(fix_lines):
    lines = []
    for line in fix_lines:
        if line.startswith("The broad fix"):
            break
        if line.startswith("  "):
            lines.append(line[2:])
    return "\n".join(lines)


def main():
    if len(sys.argv) != 2:
        print(f"usage: {sys.argv[0]} WORKROOM", file=sys.stderr)
        return 2
    if not SWITCH.exists():
        print(f"No {SWITCH} on this machine; skipping the narrow AppArmor fix check.")
        return 0
    before = sandbox_check(sys.argv[1])
    if before.get("status") != "fail":
        print(f"expected sandbox check to fail before the fix, got: {before}", file=sys.stderr)
        return 1
    script = narrow_fix_script(before.get("fix") or [])
    if not script.strip():
        print(f"sandbox check gave no narrow fix lines: {before}", file=sys.stderr)
        return 1
    print(f"Running narrow AppArmor fix from workroom doctor --json:\n{script}")
    if subprocess.run(["bash", "-euo", "pipefail", "-c", script], timeout=60).returncode != 0:
        return 1
    after = sandbox_check(sys.argv[1])
    if after.get("status") != "pass":
        print(f"expected sandbox check to pass after the fix, got: {after}", file=sys.stderr)
        return 1
    print(f"sandbox check passed: {after.get('words', '')}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
