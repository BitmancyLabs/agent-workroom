# Version numbers

Workroom's version is three whole numbers, MAJOR.MINOR.PATCH, as in [Semantic Versioning](https://semver.org/). The
left column of the page shows it, and `workroom --version` prints it. A version is a number and a section of
`CHANGELOG.md`, nothing more: making one publishes nothing. A public release is a separate step that starts with a git
tag ([publishing.md](publishing.md), Releases).

## What raises which number

**Until 0.1.0**, which is where Workroom is now: anything that starts with 0 is early development, and every version
raises only the last number, by one, whatever is in it: a new feature, a fix or a breaking change. There is no
rollover: after 0.0.99 comes 0.0.100.

**Going to 0.1.0** is the maintainer's own decision, for when a stranger could install Workroom. Nothing automatic may
ever do it. The same holds later for 1.0.0.

**From 0.1.0 on**, a breaking change or a new feature raises the middle number (and the last one starts at 0 again),
and a fix raises the last one.

**From 1.0.0 on**, it is plain Semantic Versioning: a breaking change raises the first number, a new feature the middle
one, a fix the last one.

Versions are always compared part by part, as whole numbers, never as text: 0.0.10 is newer than 0.0.9.

## Making a version

A pull request with a change never touches the number. It only adds its note in `docs/changes/`
([how](changes/README.md)).

A version is made by a pull request of its own, which a script writes, at most one a day, on a day when there are
notes waiting. A person or an agent may run it:

```
python3 scripts/version.py next
```

It moves the notes into `CHANGELOG.md`, puts them and everything under "Unreleased" under a new heading
`## 0.0.N - YYYY-MM-DD` (the date in UTC), and writes the number in `Cargo.toml` and, for the workspace's own crates, in
`Cargo.lock`. It refuses, and changes nothing, when no note is waiting, when a version was already made that day, or
when the places that hold the number disagree. The pull request holds what the script wrote and nothing else. As it
changes `Cargo.lock`, a maintainer merges it (AGENTS.md, Merging).

`python3 scripts/version.py check` fails when `Cargo.toml`, `Cargo.lock` and the script's own line (below) disagree, or
when `CHANGELOG.md` has no section for the version in `Cargo.toml`. `make test-checks` runs it.

## The database's version

The database has a version of its own ([architecture.md](architecture.md)), and `tests/install/update_rehearsal.py`
rehearses an update across it: a data folder that an older build wrote is opened by the new one, and where a copy of the
database was made, `workroom database put-back` goes back to it and the older build opens the folder again. When a step
is added to the database's changes (`STEPS` in `crates/workroom/src/db.rs`), add the last commit from before it to
`tests/install/older_builds.txt`, the list of builds to rehearse from.

## Leaving 0.0

The script only ever raises the last number. The line `SERIES = "0.0"` in `scripts/version.py` says which MAJOR.MINOR
Workroom is on, and the script refuses to run when `Cargo.toml` says another. So the first or the middle number is
raised by hand, by the maintainer, in one pull request: that line (and the test that holds it to 0.0), the version in
`Cargo.toml`, `Cargo.lock` (`cargo update --workspace --offline` writes it), and the changelog's heading, after
`python3 scripts/changelog.py fold`. From then on the script raises the last number of the new pair.
