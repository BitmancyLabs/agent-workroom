#!/usr/bin/env python3
"""Workroom's version number (docs/versioning.md): kept in Cargo.toml, copied by Cargo into Cargo.lock for the
workspace's own crates, with a section of its own in CHANGELOG.md.

usage: scripts/version.py check [ROOT]   say where the version's places disagree (exit 1 if anywhere)
       scripts/version.py next [ROOT]    make the next version from the notes waiting in docs/changes/
"""
import datetime
import importlib.util
import re
import sys
from pathlib import Path

# The MAJOR.MINOR Workroom is on. This script raises only the last number. Changing this line is the maintainer's own
# decision, made by hand and never by a script or an agent on its own (docs/versioning.md, "Leaving 0.0").
SERIES = "0.0"

spec = importlib.util.spec_from_file_location("changelog", Path(__file__).resolve().parent / "changelog.py")
changelog = importlib.util.module_from_spec(spec)
spec.loader.exec_module(changelog)

VERSION_LINE = re.compile(r'^version = "([^"]*)"$')
SECTION = re.compile(r"^## (\d+\.\d+\.\d+)(?: - (\d{4}-\d\d-\d\d))?$")
# A crate of Cargo.lock; one that came from elsewhere has a "source" line after its version.
LOCKED = re.compile(r'(?m)^(\[\[package\]\]\nname = "([^"]+)"\nversion = ")([^"]+)("\n)(?!source = )')


class Wrong(Exception):
    """A file does not hold what this script needs from it."""


def parts(version):
    """A version as three whole numbers, which compare as versions do: 0.0.10 is newer than 0.0.9."""
    if not re.fullmatch(r"(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}", version):
        raise Wrong(f'"{version}" is not a version (MAJOR.MINOR.PATCH, whole numbers)')
    return tuple(int(n) for n in version.split("."))


def read(root, name):
    return (root / name).read_text(encoding="utf-8")


def cargo_version(text):
    """Where Cargo.toml's [workspace.package] version is: the line's place in the text's lines, and the version."""
    table = ""
    for n, line in enumerate(text.split("\n")):
        if line.startswith("["):
            table = line.strip()
        found = VERSION_LINE.match(line)
        if found and table == "[workspace.package]":
            return n, found.group(1)
    raise Wrong('Cargo.toml has no version = "..." under [workspace.package]')


def own_crates(root):
    """The names of the workspace's crates (Cargo.toml: members = ["crates/*"])."""
    names = set()
    for path in sorted((root / "crates").glob("*/Cargo.toml")):
        found = re.search(r'(?m)^\[package\]\n(?:[^\[\n].*\n|\n)*?name = "([^"]+)"', path.read_text(encoding="utf-8"))
        if not found:
            raise Wrong(f"{path.relative_to(root)} has no name under [package]")
        names.add(found.group(1))
    if not names:
        raise Wrong("no crates in crates/")
    return names


def sections(text):
    """The versions CHANGELOG.md has a section for, as (version, date or None), in the file's order."""
    return [m.groups() for m in map(SECTION.match, text.split("\n")) if m]


def disagreements(root):
    """Where Cargo.toml, Cargo.lock and SERIES do not say the same version."""
    _, version = cargo_version(read(root, "Cargo.toml"))
    said = []
    if ".".join(map(str, parts(version)[:2])) != SERIES:
        said.append(f"Cargo.toml says {version}, but scripts/version.py says Workroom is on {SERIES} (SERIES)")
    locked = {m.group(2): m.group(3) for m in LOCKED.finditer(read(root, "Cargo.lock"))}
    for name in sorted(own_crates(root)):
        if name not in locked:
            said.append(f"Cargo.lock does not have the workspace's crate {name}")
        elif locked[name] != version:
            said.append(f"Cargo.lock says {locked[name]} for {name}, Cargo.toml says {version}")
    return said


def missing_section(root):
    """What is wrong with the changelog's section for the version in Cargo.toml."""
    _, version = cargo_version(read(root, "Cargo.toml"))
    there = [v for v, _ in sections(read(root, "CHANGELOG.md"))]
    if there.count(version) != 1:
        return [f"CHANGELOG.md has {there.count(version) or 'no'} section{'s' if there.count(version) else ''} "
                f"for {version}, the version in Cargo.toml (it needs one)"]
    newest = max(there, key=parts)
    return [f"CHANGELOG.md has a section for {newest}, newer than Cargo.toml's {version}"] if newest != version else []


def refuse(said):
    for s in said:
        print(f"version: {s}", file=sys.stderr)
    return 1 if said else 0


def check(root):
    try:
        return refuse(disagreements(root) + missing_section(root))
    except (Wrong, OSError) as e:
        return refuse([str(e)])


def next_version(root, today=None):
    """Raise the last number by one, with the notes and everything under "Unreleased" in the new version's section.
    Everything that can be refused is refused before a file changes."""
    today = (today or datetime.datetime.now(datetime.timezone.utc).date()).isoformat()
    try:
        said = disagreements(root)
        cargo = read(root, "Cargo.toml")
        lock = read(root, "Cargo.lock")
        own = own_crates(root)
        line, old = cargo_version(cargo)
        major, minor, patch = parts(old)
        new = f"{major}.{minor}.{patch + 1}"
        for version, date in sections(read(root, "CHANGELOG.md")):
            if parts(version) >= parts(new):
                said.append(f"CHANGELOG.md already has a section for {version}")
            if date == today:
                said.append(f"{version} was made today ({today}, UTC): at most one version a day")
        if not changelog.notes(root):
            said.append("no note is waiting in docs/changes/, so there is nothing to make a version of")
    except (Wrong, OSError) as e:
        said = [str(e)]
    if refuse(said) or changelog.fold(root):
        return 1

    lines = read(root, "CHANGELOG.md").split("\n")
    at = lines.index(changelog.HEADING) + 1
    lines[at:at] = ["", f"## {new} - {today}"]
    (root / "CHANGELOG.md").write_text("\n".join(lines), encoding="utf-8")

    lines = cargo.split("\n")
    lines[line] = f'version = "{new}"'
    (root / "Cargo.toml").write_text("\n".join(lines), encoding="utf-8")

    raised = LOCKED.sub(lambda m: m[1] + (new if m[2] in own else m[3]) + m[4], lock)
    (root / "Cargo.lock").write_text(raised, encoding="utf-8")
    print(f"version: {old} -> {new}")
    return 0


def main(argv):
    if len(argv) not in (2, 3) or argv[1] not in ("check", "next"):
        print(__doc__, file=sys.stderr)
        return 2
    root = Path(argv[2]) if len(argv) > 2 else Path(__file__).resolve().parent.parent
    return check(root) if argv[1] == "check" else next_version(root)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
