# The one task surface. `make setup` once per clone, then `make ci` before a change goes up: CI runs the same command.
SHELL := /bin/bash
.SHELLFLAGS := -eu -o pipefail -c
.DEFAULT_GOAL := ci
PYTHON ?= python3

.PHONY: setup ci hooks public design test-checks test-web web web-deps page-built readme-shots rust test-phone test-fence test-flow test-page test-fresh test-install licences given-up pr run install uninstall dist

# Turn the git hooks on for this clone. A contributor needs nothing else. A maintainer passes the list of private
# names and the leak gate:  make setup PRIVATE_NAMES_FILE=/path/to/list LEAK_GATE=/path/to/gate
PRIVATE_NAMES_FILE ?= none
LEAK_GATE ?=
# A clone of a user whose hooks run from one global folder (`git config --global core.hooksPath`) keeps that folder:
# a local core.hooksPath would switch the global hooks off. There setup asks the global hooks to run this clone's
# .githooks after their own (`pushcheck.ownHooks`), and `make hooks` checks that the global hooks honour it.
# The global folder counts only when each of its commit-msg, pre-commit and pre-push hooks reads pushcheck.ownHooks;
# any other global folder (husky, a template) gets the local .githooks as before.
GLOBAL_HOOKS = $(shell git config --global --type=path --get core.hooksPath)
HONOURS_OWN = for h in commit-msg pre-commit pre-push; do grep -qs pushcheck.ownHooks "$(GLOBAL_HOOKS)/$$h" || exit 1; done
setup:
	@if [ -n "$(GLOBAL_HOOKS)" ] && ( $(HONOURS_OWN) ); then \
	  if git config --local --get core.hooksPath >/dev/null; then git config --unset core.hooksPath; fi; \
	  git config pushcheck.ownHooks true; \
	else git config core.hooksPath .githooks; fi
	git config publictext.names "$(PRIVATE_NAMES_FILE)"
	@if [ -n "$(LEAK_GATE)" ]; then git config leakgate.path "$(LEAK_GATE)"; fi
	@echo "setup: hooks are on for this clone"

# The quick checks that read the tree and write nothing in it run CI_JOBS at a time, first, so a refused word is said in
# seconds; the rest run one after another, as before (the flow and page checks run several at a time of their own).
CI_JOBS ?= 4
ci: hooks
	@$(MAKE) --no-print-directory -j$(CI_JOBS) --output-sync=target public design test-checks licences
	@$(MAKE) --no-print-directory test-web rust test-fence test-flow test-page test-phone test-install
	@echo "ci: every check passed"

# A clone without the hooks would push unchecked, so the local check refuses to pass there. CI has no hooks to run.
# The setting is the clone's, so its worktrees share it: `make setup` once in the clone or any worktree of it. A copy
# in no git repository (a sandbox's copy of a task, where GIT_DIR points nowhere) cannot push, so there is nothing to
# check: it says so and passes, and the other targets run there as anywhere.
hooks:
	@if [ -z "$${CI:-}" ] && ! git rev-parse --git-dir >/dev/null 2>&1; then \
	  echo "hooks: NOT RUN, this folder is in no git repository, so nothing pushes from here"; exit 0; fi; \
	[ -n "$${CI:-}" ] || [ "$$(git config --get core.hooksPath)" = .githooks ] \
	  || { [ -z "$$(git config --local --get core.hooksPath)" ] && [ "$$(git config --local --type=bool --get pushcheck.ownHooks)" = true ] \
	       && [ -n "$(GLOBAL_HOOKS)" ] && ( $(HONOURS_OWN) ); } \
	  || { echo "hooks: the git hooks are off in this clone, so a push from it would not be checked." >&2; \
	       echo "  Run once: make setup   (the setting is the clone's, so its worktrees share it)" >&2; exit 1; }

public:
	$(PYTHON) scripts/check_public_text.py .

# The page's design files (crates/workroom/web/design) are copies from the design source, pinned in DESIGN-SOURCE:
# a change made here instead of there is refused. The kit's own guard (kit-guard.mjs, installed with the kit) refuses an
# edited kit file too, and the page's source where it breaks a lesson the kit learned: crypto.randomUUID or
# navigator.clipboard called bare (both missing on a plain-http address that is not localhost), or a root with no
# ErrorBoundary. Needs Node.js; without it the guard says so and passes, but not in CI.
design:
	$(PYTHON) scripts/check_design_copy.py
	@if command -v node >/dev/null; then node $(WEB)/src/components/workbench/kit-guard.mjs $(WEB); \
	else echo "design: kit-guard NOT RUN, there is no Node.js on this machine"; [ -z "$${CI:-}" ]; fi

# The checks' own tests: each rule must refuse a planted example. A file at a time in a process of its own, CHECK_JOBS
# side by side, the longest first (`# seconds: N` in a file says how long it takes; a file says it from 5 seconds up).
# They too have no network, as in a task. Two that look at the place they run in go once more in this one as it is.
CHECK_JOBS ?= 4
test-checks:
	$(PYTHON) scripts/as_in_a_task.py $(PYTHON) scripts/side_by_side.py --jobs $(CHECK_JOBS) $(foreach f,$(sort $(wildcard tests/checks/test_*.py)),"$(PYTHON) -m unittest discover -s tests/checks -p $(notdir $(f))")
	$(PYTHON) tests/checks/test_as_in_a_task.py
	$(PYTHON) tests/checks/test_as_user.py

# The page's React program is in crates/workroom/web-app, built into web/ui.js and the files beside it, which git ignores.
# scripts/build_page.sh builds them when they are missing or older than their source; `make web` checks the types too.
WEB = crates/workroom/web-app
# The most the page's program may weigh, gzipped as the server sends it. A phone fetches it on a first visit. Raised from
# 450 when the page moved to the design source's kit and shadcn/ui (Base UI, Tailwind's classes): 471 KB then. Raised
# from 600 for the workflow graph (React Flow, about 86 KB) on top of the new pages: 620 KB then. Raised from 700 when
# the page had grown to it (goals, links, dictation, pictures, https) and requests between goals added 2 KB: 702 KB
# then. The next raise should be a split of the page instead, so a first visit fetches less. Split: the workflow graph
# (ui-graph.js, about 89 KB) is fetched only when a graph is shown, and is not counted here: 636 KB then. Split again at
# 718: most pages of the left column, the settings and the setup steps (ui-pages.js, about 130 KB) are fetched a moment
# after the page shows, and are not counted: 596 KB then. A new page goes there (web-app/src/pages/registry.tsx).
WEB_BUDGET_KB = 720
web-deps:
	scripts/build_page.sh --packages
web:
	scripts/build_page.sh --types
page-built:
	@scripts/build_page.sh

# The page's types hold, it builds within the budget, and its helpers that need no browser hold (tests/web-lib.mjs), as
# does the extension Pi gets its tools from (tests/pi-tools.mjs). Needs Node.js 22.12 or newer with npm on PATH.
test-web:
	@command -v npm >/dev/null || { echo "test-web: NOT RUN, there is no npm on this machine" >&2; exit 1; }
	@$(MAKE) --no-print-directory web
	node crates/workroom/tests/web-lib.mjs
	node crates/workroom/tests/pi-tools.mjs
	@extra=$$(git ls-files --others --exclude-standard -- 'crates/workroom/web/*.js'); [ -z "$$extra" ] \
	  || { echo "test-web: the build wrote a file the server does not serve: $$extra" >&2; exit 1; }
	@kb=$$(( $$(cat crates/workroom/web/ui.js crates/workroom/web/ui.css | gzip -9 | wc -c) / 1024 )); \
	  echo "test-web: ui.js and ui.css weigh $$kb KB gzipped (budget $(WEB_BUDGET_KB) KB); fetched later: ui-pages.js $$(( $$(gzip -9c crates/workroom/web/ui-pages.js | wc -c) / 1024 )) KB, ui-graph.js $$(( $$(gzip -9c crates/workroom/web/ui-graph.js | wc -c) / 1024 )) KB"; \
	  [ $$kb -le $(WEB_BUDGET_KB) ] || { echo "test-web: over the budget" >&2; exit 1; }

# CARGO_TEST_FLAGS=--no-fail-fast tries every package though one failed, as the nightly run wants it.
CARGO_TEST_FLAGS ?=
rust:
	cargo fmt --all --check
	cargo clippy --locked --workspace --all-targets -- -D warnings
	cargo test --locked --workspace $(CARGO_TEST_FLAGS) --config 'target."cfg(target_os = \"linux\")".runner = ["$(CURDIR)/scripts/as_in_a_task.py", "--crate"]'

# The sandbox, started for real and judged from outside it. Needs bubblewrap. Built with the workspace's features (one
# build of the libraries both programs share, which `-p fence` alone would build a second time with fewer).
test-fence:
	cargo build --locked --workspace --bin workroom-fence
	$(PYTHON) crates/fence/tests/live.py target/debug/workroom-fence

# What a person does with a task, from the start to the merge, with a stand-in for the agent program. Needs bubblewrap and
# socat. Its parts run FLOW_JOBS at a time, the first walk among them, each with a Workroom of its own; most of their
# time is spent waiting, not computing. FLOW_JOBS=1 runs everything one after another, in one process.
# FLOW_SHARD=K/N runs share K of N (CI splits the flow between runners, by the seconds each part says in its own file).
FLOW_JOBS ?= 4
FLOW_SHARD ?=
test-flow:
	cargo build --locked --workspace
	$(PYTHON) crates/workroom/tests/flow.py target/debug/workroom --jobs $(FLOW_JOBS) $(if $(FLOW_SHARD),--shard $(FLOW_SHARD))

# The page in a real browser, with the same stand-in, and each kit page's own checks (tests/pages-*.mjs), PAGE_JOBS at a
# time, each with a Workroom and a browser of its own. Needs Node.js 22 and Chromium or Chrome; without a browser it says
# so and passes, but not in CI.
# The longest files start first; PAGE_SHARD=K/N runs share K of N, as FLOW_SHARD does.
PAGE_JOBS ?= 3
PAGE_SHARD ?=
test-page: page-built
	cargo build --locked --workspace
	$(PYTHON) scripts/side_by_side.py --second-go --jobs $(PAGE_JOBS) $(if $(PAGE_SHARD),--shard $(PAGE_SHARD)) $(foreach f,crates/workroom/tests/page.mjs $(sort $(wildcard crates/workroom/tests/pages-*.mjs)),"node $(f) target/debug/workroom")

# The flow parts and page tests whose own file this branch's commits add or alter, several times each (scripts/fresh_tests.py).
# Not part of `make ci`: it compares with main, and on main there is nothing to compare with. CI runs it in a job of its own.
test-fresh:
	@names=$$($(PYTHON) scripts/fresh_tests.py --list); if [ -n "$$names" ]; then \
	  $(MAKE) --no-print-directory page-built; cargo build --locked --workspace; \
	  $(PYTHON) scripts/fresh_tests.py target/debug/workroom; fi

# Every tab, button and menu of the page tapped as a finger taps it, on phone sizes, in Chromium and, where it is
# installed, WebKit (Safari's engine). CI installs WebKit; elsewhere a missing WebKit is said and skipped.
test-phone: page-built
	cargo build --locked --workspace
	@if [ -n "$${CI:-}" ] && [ -d $(WEB)/node_modules ]; then :; else $(MAKE) --no-print-directory web-deps; fi
	node crates/workroom/tests/phone.mjs target/debug/workroom

# The README's banner and pictures, taken again from a made-up demo and put in docs/assets (about a minute; needs
# Chromium or Chrome). Run it when the page looks different from them. Where this shell is root, run the last line through
# scripts/as_user.sh, with a folder that user can write to in place of docs/assets.
readme-shots: page-built
	cargo build --locked --workspace
	node scripts/readme_shots.mjs target/debug/workroom docs/assets

# Build the program and serve the page on this machine.
run: page-built
	cargo build --locked --release --workspace
	target/release/workroom start

# Build the programs and put a copy of each in BINDIR (default ~/.local/bin), side by side, as scripts/install.sh does
# with a release. A copy of its own, so that the next build here does not change what runs.  make install BINDIR=DIR
BINDIR ?= $(HOME)/.local/bin
install:
	scripts/install.sh --from-source --dir "$(BINDIR)"

uninstall:
	scripts/install.sh --uninstall --dir "$(BINDIR)"

# The install script, with stand-ins for the programs; then `workroom service` for real, as a systemd user service of
# a name, a data folder and a port of its own (without a systemd user manager it says NOT RUN, but not in CI).
test-install:
	$(PYTHON) -m unittest discover -s tests/install -p 'test_*.py'
	cargo build --locked --workspace
	$(PYTHON) tests/install/service_live.py target/debug/workroom

# The release archive for this machine's architecture, as the release workflow makes it: the two programs side by side
# (workroom finds workroom-fence beside itself), the licence, the notices, the README and the changelog, in one folder.
# The same commit gives the same archive: the files' times are the commit's, and owners, modes and order are fixed.
#   make dist          writes dist/workroom-VERSION-ARCH-linux.tar.gz and prints its path
VERSION = $(shell sed -n 's/^version = "\(.*\)"$$/\1/p' Cargo.toml | head -n 1)
ARCH = $(shell uname -m)
DIST = workroom-$(VERSION)-$(ARCH)-linux
# A release program has no test hooks (crates/workroom/src/test_hooks.rs): the name of one in the program would mean the
# code that reads it was built in.
dist: page-built
	cargo build --locked --release --workspace
	@! grep -qa WORKROOM_TEST_ target/release/workroom \
	  || { echo "dist: the release program holds a WORKROOM_TEST_ name, which is for debug builds only" >&2; exit 1; }
	mkdir -p dist
	tar --sort=name --owner=0 --group=0 --numeric-owner --mtime=@$$(git log -1 --format=%ct) \
	  --mode='u+rwX,go+rX,go-w' --transform 's,^,$(DIST)/,' -czf dist/$(DIST).tar.gz \
	  -C target/release workroom workroom-fence -C ../.. LICENSE NOTICE README.md CHANGELOG.md
	@echo dist/$(DIST).tar.gz

# Every dependency has a licence this project can ship with.
licences:
	$(PYTHON) scripts/check_licences.py

# Is a package we use withdrawn, or given up by its maker? Not part of `make ci`: it needs the network, and what somebody
# gives up today must not stop everybody's work. The second half runs also when the first has failed.
# cargo-deny reads withdrawals only from cargo's own copy of the registry's index, which cargo does not renew while
# Cargo.lock is complete: an empty cargo home for the run has all of it fetched anew. What it could not look up is only
# a warning to it (index-failure), and no pass here.
given-up:
	@ended=0; home="$$(mktemp -d)"; trap 'rm -rf "$$home"' EXIT; \
	if cargo-deny --version >/dev/null 2>&1; then \
	  CARGO_HOME="$$home" cargo-deny check -D index-failure advisories || ended=1; \
	else echo "given-up: the Rust packages were NOT checked, there is no cargo-deny on the PATH. Run once:" >&2; \
	     echo "  cargo install --locked cargo-deny@0.22.3" >&2; ended=1; fi; \
	$(PYTHON) scripts/given_up.py || ended=1; exit $$ended

# Open a draft pull request for the current branch from a file (first line: title; rest: body). The text is checked
# first, because the edit history of a pull request stays public.   make pr TEXT=/tmp/pr.md
pr:
	$(PYTHON) scripts/check_public_text.py . --text "$(TEXT)"
	gh pr create --draft --title "$$(head -n 1 "$(TEXT)")" --body-file <(tail -n +2 "$(TEXT)")
