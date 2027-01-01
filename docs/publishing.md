# How a change becomes public, and how it ships

Everything in this repository is public from its first push: branches, commit messages, pull requests and build logs.
Deleting something later does not take it back. So the checks run by themselves, as early as they can.

## The path of a change

| Step | What runs | What it refuses |
|---|---|---|
| `git commit` | `.githooks/pre-commit`, `.githooks/commit-msg` | Private text in the staged files or the message |
| `git push` | `.githooks/pre-push` | The same in every commit the remote does not have yet and the whole tree; for maintainers also credentials and wrong commit identities; a push that rewrites a branch (see below) |
| Arriving at GitHub | Push protection | Credentials in a known format |
| `make pr` | The same text check | Private text in the pull request's title or body |
| Pull request | CI: `checks` and `secrets` | All of the above again, and a credential anywhere in history |
| Merge | The rules for `main` | A direct push, a force push, or a merge while a check is red |

The push hook is the one that matters most, because a pushed branch is public before CI starts. CI is there for a
clone that had no hooks. `make ci` fails in a clone where the hooks are off.

If your hooks run from one global folder (`git config --global core.hooksPath`) whose `commit-msg`, `pre-commit` and
`pre-push` read the setting `pushcheck.ownHooks`, `make setup` keeps that folder, because a local `core.hooksPath`
would switch it off. It sets `pushcheck.ownHooks` instead, which asks the global hooks to run this clone's
`.githooks` after their own. Any other global folder gets the local `.githooks`, as before.

The push hook lets any branch move forward. A push that rewrites a branch (a forced push) passes only on an agent's own
branch, `claude/` or `workroom/`, and never on the default branch.

Where the global hook is the push check of [gh-workflows](https://github.com/Ait0u5hi/gh-workflows)
(`scripts/push-check.py`), it has run the same text check on the push already, so `.githooks/pre-push` leaves that part
out. It keeps what the shared check does not do, the rule on rewriting and a configured leak gate, and does all of it in
a clone without the shared check. The shared check does not read a push to a private repository or to a folder on the
same machine, so with it those pushes get no text check.

The leak gate of a maintainer's clone reads the whole tree, so one false hit on `main` refuses every push from there. A
line that was read and holds no secret is excused in `.leakgate-line-allow`, by its hash, its file and a reason, and
only as long as it stays exactly as it is. `tests/checks/test_leak_gate_list.py` fails when an entry excuses no line any
more, in the change that edited or moved the line.

## What is checked

`scripts/check_public_text.py` describes every rule at its top. A file that matches no line of
`.github/public-text-files.txt` is refused too, so a new kind of file is a decision and not an accident.

The check is a copy, byte for byte, of `scripts/check-public-text.py` in
[gh-workflows](https://github.com/Ait0u5hi/gh-workflows), which keeps the full tests of every rule.
`scripts/vendored.sha256` records the copy's hash and source commit, and `make test-checks` fails when the file
differs from it. To change the check, change it there and copy it here again.
With no mode given, as `make public` runs it, the check reads the files git tracks and the new ones git does not
ignore, so a file that was written and not yet added is read too. A copy with no list of private names says so
with `git config publictext.names none`; the check's refusal names a way for one run where the settings cannot be
written. `PRIVATE_NAMES` holds the names themselves, never the word `none`.
The check of the sign-in, `scripts/sign_in_check.py`, is pinned the same way: a copy of
`conformance/sign_in_check.py` in [Latchwise](https://github.com/Ait0u5hi/latchwise) (Apache-2.0, named in `NOTICE`).
This copy is newer than the file there: it adds `--live-path` (rule SI-26). Its source commit is added to
`scripts/vendored.sha256` once that version is on GitHub.

The names of private machines, repositories and people are a special case: a list of them in this repository would
publish them. The list stays outside. A maintainer's clone reads it from a file, CI can read it from the secret
`PRIVATE_NAMES`, and a finding never prints the name. In CI only the "private names" job gets the list,
and it runs main's copy of the checker on the change as data: a pull request's own code never sees it.

The checks have tests that plant a violation of each rule and require a refusal (`make test-checks`).

## Bringing in existing code

Code from a private prototype comes in by files, never by history. Each piece is one pull request, builds and passes
its tests on its own, and has been read for private text as well as checked for it. Nothing derived from
copyleft-licensed code comes in.

## Releases

A version and a release are two things. [versioning.md](versioning.md) says how Workroom's version number goes up; most
versions are only a number and a section of the changelog. A release publishes one of them, and starts with its tag.

`.github/workflows/release.yml` does steps 3 and 4's first half; `make dist` makes the same archive on any machine, for
trying it.

1. A pull request of its own makes the version: `python3 scripts/version.py next` moves the notes in `docs/changes/`
   and everything under "Unreleased" in `CHANGELOG.md` under a heading `## X.Y.Z - YYYY-MM-DD`, and writes the number
   in `Cargo.toml` and `Cargo.lock`.
2. When that version is to be released, a maintainer pushes the tag `vX.Y.Z` on the commit of `main` that merged it, so
   the release holds what its changelog section says.
3. CI builds that tag on GitHub's own machines, for Linux on x86-64 and ARM64 (on Ubuntu 22.04, so the programs also run
   on systems with an older C library). It refuses a tag that does not match the version, is not on `main`, or has no
   changelog section. On each machine it runs the Rust tests, the sandbox test and the flow test (what only a newer
   bubblewrap than 22.04's can show, CI has shown on Ubuntu 24.04 before the merge), builds the archive and starts both
   programs from it. As in the merge queue and the nightly run, a flow part that fails runs once more alone, at most
   three, and none that tests the sandbox, sign-in or permissions; one that then passes is named as a fault to repair on
   the run's page. Then it writes `SHA256SUMS`, a signed statement of how the archives were built (GitHub's
   build provenance), a list of the Rust crates they are built from (`sbom.cdx.json`, CycloneDX, read from `Cargo.lock`)
   with a signed statement binding it to the archives, and makes a *draft* release with the changelog section as its
   notes and the list attached.
4. A maintainer installs from the draft on a clean machine, following only the README, and then publishes it.

A pull request that changes the workflow or the `Makefile` runs the build half, without a release, so the workflow is
tried before a tag needs it.

`.github/workflows/nightly.yml` checks the release path every night at 07:23 UTC (and by hand, or on a pull request
that changes the workflow or one of the files it tries). It never runs in the merge queue and no
rule waits for it. It builds the archive and `SHA256SUMS` on Ubuntu 22.04 for x86-64 and ARM64, installs each in a
clean Ubuntu 24.04 container with no compiler or Node.js (`tests/install/archive_install.sh`), and on Ubuntu 24.04
runners checks the narrow AppArmor fix printed by `workroom doctor --json` and runs `tests/install/service_live.py` on
the installed archive. It also runs the README's Quick start as `main` publishes it, in bare containers of Ubuntu 24.04,
Debian 13 and Fedora 45 (`tests/install/quick_start.sh --published`, the image given by `QUICK_START_IMAGE`); before the
merge, the job `quick-start` in `ci.yml` runs the changed one
when a change touches the README, the installer or another file that job names. Four more jobs run beside these.
`tests-arm64` runs the Rust, sandbox, install and flow tests on an ARM64 machine, because `ci.yml` tests on x86-64
alone. `agents` installs the newest release of each agent program, on both kinds of machine, and tries each in the
installed Workroom without a sign-in (`tests/install/newest_agents.py`). `update` builds each older commit that
`tests/install/older_builds.txt` names, and has the new Workroom open the data folder the old one wrote, and the way
back (`tests/install/update_rehearsal.py`). `given-up` runs `make given-up`, described below. A failing scheduled run
comments on (or opens) the one open issue labelled `nightly-failed`, titled "The nightly run fails"; a passing one closes it.

`make given-up` says when a package we use was withdrawn or given up by its maker: `cargo deny` looks up the Rust
packages (`deny.toml`), and `scripts/given_up.py` asks the npm registry about each release in the page's lock file. It
needs the network and is not part of `make ci`, because a package given up today must not stop everybody's work. What
has to stay for now gets an exception with a reason: in `scripts/given_up_allowed.json` with a last day, refused when it
is past or more than 90 days ahead; in `deny.toml` whoever reads the change keeps to the 90 days, and the exception for
a withdrawn Rust release has no last day, so it is taken out by hand.

No release is built on a personal machine, and no publishing key is stored on one. A published version is never
changed: a bad one is marked as such and followed by a new one.

The program runs on the user's own machine, so there is no server to deploy to. Going back means installing the
previous version. A change to stored data must say in the changelog whether the previous version can still read it.

## Repository settings

These cannot be set from a file, so a maintainer sets them once:

- Import `.github/rulesets/main.json` under Settings, Rules, Rulesets. It asks for GitHub's merge queue, which is only
  offered to a repository owned by an organization: each pull request is tested together with the ones queued ahead
  of it (CI runs on `merge_group`), so branches need not be brought up to date by hand. The queue's run is the one
  that tests a change in full; a pull request's own run is the quick part of CI, with the tests it
  adds or alters several times each. A copy owned by a personal
  account drops the `merge_queue` rule and sets `strict_required_status_checks_policy` back to true, and, having no
  queue to run the long checks, adds the Actions variable `CI_PULL_REQUESTS` with the value `full` (Settings, Secrets
  and variables, Actions, Variables): its pull requests then run every job, and so does the lint job on
  `main` after each merge. Without the variable that job takes it that the queue has tested what is on `main`, and runs only
  to fill the cache of built crates. The same variable turns full pull request runs back on here, without a change to the
  workflow.
- Turn on "Allow auto-merge" under Settings, General. Contributors turn it on for a ready pull request, and the
  queue merges it once it passes (AGENTS.md, Merging). No workflow adds pull requests to the queue: an entry added
  with a workflow's own token starts no CI run, because GitHub does not start workflows for what that token does,
  so the entry would wait for the queue's timeout.
- Turn on private vulnerability reporting, secret scanning and push protection under Settings, Advanced Security.
- Optionally add the Actions secret `PRIVATE_NAMES`, one name per line.
