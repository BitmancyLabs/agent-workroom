# Instructions for coding agents

This repository is public from the first push, and it is being filled piece by piece. Read these first:

- [docs/architecture.md](docs/architecture.md): the parts, how they fit, and what each protects against
- [docs/roadmap.md](docs/roadmap.md): what is here, what is next, and what the first version leaves out
- [docs/publishing.md](docs/publishing.md): the path from a change to a release
- [docs/versioning.md](docs/versioning.md): what Workroom's version number means, and how the next one is made
- [docs/finding-bugs.md](docs/finding-bugs.md): how bugs are looked for, written down and handed on

## Commands

- `make setup` once in a clone: it turns the git hooks on.
- Do not run the whole of `make ci` before a push. Run the quick checks (`make hooks public design test-checks rust`)
  and the long checks of what you changed: its flow parts and page test files, and `make test-web` after a change to
  the page. Then push. On the pull request CI runs the quick part (the text and secret checks, lint, the unit tests,
  licences: one job, about three minutes) and, several times each, the flow parts and page tests the change adds or
  alters. The merge queue runs every target of `make ci` once, on the pull request
  merged with `main`, in jobs side by side on GitHub's hosted runners (flow in two shares, page in four, about eight
  minutes in all), so the long checks you did not run yourself fail there, not on the pull request. To see them on a
  branch that is not ready for the queue, start a full run by hand: `gh workflow run ci.yml --ref BRANCH` (or
  `gh api -X POST repos/OWNER/REPO/actions/workflows/ci.yml/dispatches -f ref=BRANCH`, or "Run workflow" under
  Actions, CI).
- Read the results back instead of waiting for a person to: `gh api repos/OWNER/REPO/commits/SHA/check-runs` lists
  each job and how it ended, and `gh api repos/OWNER/REPO/actions/jobs/JOB/logs` prints a failed job's log. Run the
  failed part locally to reproduce it, fix it, and push again.
- Each part of the flow check is a file of its own, `crates/workroom/tests/flow_PART.py` (the first walk is
  `flow_walk.py`), beside what they share in `flowlib.py`. To run one part:
  `python3 crates/workroom/tests/flow.py target/debug/workroom --only PART`; one page file:
  `node crates/workroom/tests/pages-NAME.mjs target/debug/workroom`.
- In a container whose shell is root (a cloud workspace), the sandbox cannot start for root, so every flow and page
  test ends at its first start. `scripts/as_user.sh COMMAND...` runs the command as an ordinary user in a copy that
  user owns, for example `scripts/as_user.sh python3 crates/workroom/tests/flow.py target/debug/workroom --only PART`
  (with no command: the whole flow test). Build first; where the shell is not root it runs the command as it is.
- A new flow part or page test is a new file and nothing else: no list names them. The part is the function
  `PART(base, others)` in `flow_PART.py`. When it takes more than a few seconds, a line `# seconds: N` right above that
  function (`// seconds: N` at the top of a page test) says so, and CI's shares are split by it. When no source file has
  the test's name, a line `# fits: FILE...` (`// fits:` in a page test) says which files it tests, for the quick check.
  CI runs a new or changed one several times on the pull request, and one failure fails it: commit, then `make test-fresh`
  does the same in a clone.
- A test waits for the thing itself, never for a time that is long enough: the stand-in agent goes on from `waitfor go`
  when the test calls `h.go(task)` (`w.go(id)` in a page test), a command from `GATE` at `open_gate(h)`, and a debug build
  takes shorter limits from the test (`crates/workroom/src/test_hooks.rs`). A fixed sleep is only for what must *not*
  happen. When a file gets past about 30 seconds, give its later checks a part or file of their own.
- While you work, use the quick check instead of putting a command together: `run_check` with `quick` in a Workroom task,
  `python3 scripts/quick_check.py` in a clone. It builds once, runs the tests that fit what you changed, and says what it
  left out ([docs/quick-check.md](docs/quick-check.md)). It is not the check. A new source file
  it says it has no rule for gets a `fits:` line in the new test that is for it, or else a line in
  `scripts/quick_check_rules.py`.
- The quickest way to one failing test, from quickest: `cargo test -p CRATE NAME` for a Rust test;
  `cargo build --workspace` then one page file (about 30 to 40 s each; a page test starts `workroom`, which needs
  `workroom-fence` beside it, so `-p workroom` alone is not enough); `LAYOUT_ONLY="VIEW WIDTH"` (see
  `layout-check.mjs`) for one place at one width instead of all of them (about 160 s). `page.mjs` is a walk in three
  sections, each a file to run (`page.mjs`, `pages-reply-box.mjs`, `pages-more-tasks.mjs`: 25 to 45 s); in a section
  each step builds on the one before, so it has no way to run one of its checks alone. In a
  Workroom task, `run_check` keeps what the last run built (`target/`), so a build where no Rust changed only
  checks what is there; build only the crate you need. The quick check builds in the same `target/`, so set no
  `CARGO_PROFILE_...` or `RUSTFLAGS` of your own (all would be built twice), and build with `run_check`, not in your own
  shell: a `target/` in your own copy takes the place of the kept one, and no run's build is kept any more.
- In CI, a flow part or page test that failed runs once more at the end of its job; one that passes then is
  named in a warning on the run's page. That is a fault to repair, not to live with. `scripts/second_go.py` says which
  tests get no second go: those of the sandbox, sign-in and permissions, and those your change adds or alters. A new test
  of such a thing says so by its line `# fits:`, or gets a word in `ALSO` there.
- `make pr TEXT=FILE` opens a draft pull request after checking its text (first line: title; rest: body).
- `scripts/merge_main.sh` brings the newest `main` into your branch when it conflicts with `main` (the merge queue
  tests every pull request on top of the newest `main`, so a branch that merges cleanly need not be brought up to date).
  The changelog merges by union (new notes go in `docs/changes/`, which never conflicts).
- git does not keep the page's built files (`crates/workroom/web/ui.js` and those beside it): `scripts/build_page.sh`
  builds them when they are missing or older than their source, and the page tests' make targets run it. Run it before
  `cargo build` when you run a page test by itself; a debug build without them holds a page that says so. A branch begun
  when they were still in git has an older `merge_main.sh`, which would put them back: bring `main` in with
  `git show origin/main:scripts/merge_main.sh | bash` (after `git fetch origin main`).

## Merging

`main` takes changes only through GitHub's merge queue: it tests each pull request on top of `main` and the pull
requests queued ahead of it, and merges it when the required checks pass. That run is the full test of a change; a
pull request that fails it leaves the queue, and joins again after a fix. There is no merge bot. When a pull request
is ready (not a draft), turn on auto-merge for it yourself, and it joins the queue once its own checks pass:
`gh pr merge NUMBER --auto --merge` (or "Enable auto-merge" on the pull request's page).

Turning on auto-merge is pressing the merge button in advance: do it only for a pull request you would merge by hand.
One that changes `.github/`, the `Makefile`, a dependency or lock file, a licence, or a security boundary (the
sandbox, the proxy, the environment rules, the record, sign-in, secrets) is merged only by a maintainer, or with a
maintainer's go-ahead, after the diff has been read; say in the pull request which of these it touches. Split a pull
request that is too big to read in one sitting.

## Rules

- Work on a branch, one logical change per commit. `main` takes pull requests only.
- Never go around a hook (`--no-verify`) or weaken a check to get a change through. If a check is wrong, fix it in its
  own change, with a test.
- Write for a reader who has only this repository. No private names, home paths, private addresses, chat ids or tokens,
  in files, commit messages or pull requests.
- Do not bring in code under a copyleft licence (GPL, AGPL), or code written from reading such code.
- A new dependency needs a reason in the pull request and a licence that `make licences` accepts.
- A change to a security boundary (the sandbox, the proxy, the environment rules, the record) needs a test that fails
  without it, and a matching change in `docs/architecture.md` if what is promised changes.
- Reverse an earlier design choice openly: say so in the pull request, not silently in code.
- Open an issue only after the checks in docs/finding-bugs.md: the bug is still there on the newest `main`, no open or
  closed issue already has it, and you are sure of it. At most five new issues a session, labelled `found-by-agent`;
  the rest go in one sorted list, each with the commit it was checked on.
- A change to something a person does on the page comes with a page test that does it the way a person does, through
  the browser. A fix for a real agent's habit teaches the stand-in agent that habit too.
- Say what was run and what it printed. A check that was not run is reported as not run.
- For a change a user or contributor would notice, add a note as a new file `docs/changes/SHORT-NAME.md` (one Markdown
  list item, as in `CHANGELOG.md`; docs/changes/README.md), not a line in `CHANGELOG.md`: two pull requests then never
  conflict over it. Never touch the version number in a pull request with a change: `python3 scripts/version.py next`
  makes the next version from the waiting notes, in a pull request of its own (docs/versioning.md).
- A change someone who used Workroom yesterday would notice on the page today (a new place, something that moved) also
  gets an entry, a new file `crates/workroom/src/news/YYYY-MM-DD-SHORT-NAME.json` with the date and time (UTC) you
  write it, which give its place in the list (crates/workroom/src/news/README.md): the What's new window and its one
  notification after an update read it (docs/notices.md).
- For any change to the page, follow `crates/workroom/web/design/AI_RULES.md`: build from the kit in
  `web-app/src/components/workbench` and shadcn/ui, style with semantic classes, no literal colours. The theme and the
  kit are copies from the design source; change them there and export again (`crates/workroom/web/design/README.md`).
