#!/usr/bin/env bash
# Bring the newest main into the current branch, as the rules for main ask before a merge (a branch must be up to date).
#
# The changelog merges by union (.gitattributes), so two pull requests' new lines are both kept. A conflict is left for
# you, listed, with the merge message ready for `git commit --no-edit`. A branch from before the page's built files
# (web/ui.js and those beside it) left the repository may have changed them: they are taken out, as on main.
#
# usage: scripts/merge_main.sh [REMOTE]        (REMOTE defaults to origin)
set -euo pipefail
remote="${1:-origin}"
built='crates/workroom/web/ui(-graph)?\.js|crates/workroom/web/ui\.css|crates/workroom/web/ui-licences\.txt'
branch="$(git symbolic-ref --quiet --short HEAD)" || { echo "merge_main: not on a branch" >&2; exit 1; }
[ "$branch" != main ] || { echo "merge_main: on main; this is for a working branch" >&2; exit 1; }
if ! git diff --quiet || ! git diff --cached --quiet; then
  echo "merge_main: commit or stash your changes first" >&2; exit 1
fi
# A shallow clone fetches only recent history; enough for git to find where the branch left main.
if [ "$(git rev-parse --is-shallow-repository)" = true ]; then
  git fetch --depth=200 "$remote" main
else
  git fetch "$remote" main
fi
# A message of our own: some commit-message checks refuse git's default, which names both branches.
if git merge --no-edit -m "Merge main into this branch" FETCH_HEAD; then
  exit 0
fi
mapfile -t gone < <(git diff --name-only --diff-filter=U | grep -Ex "$built" || true)
if [ "${#gone[@]}" -gt 0 ]; then
  git rm -q --cached -- "${gone[@]}"
fi
mapfile -t left < <(git diff --name-only --diff-filter=U)
if [ "${#left[@]}" -gt 0 ]; then
  echo "merge_main: these need your hand; then git add them and git commit --no-edit:" >&2
  printf '  %s\n' "${left[@]}" >&2
  exit 1
fi
# git refused to begin, and said why.
[ "${#gone[@]}" -gt 0 ] || exit 1
echo "merge_main: only the page's built files conflicted, which git no longer keeps"
git commit --no-edit
