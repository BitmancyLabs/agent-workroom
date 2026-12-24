#!/usr/bin/env bash
# End a CI job at once when nobody waits for it any more. When one change falls out of the merge queue, GitHub tests
# those behind it anew on a branch of its own, and deletes the branch it had made before, but the jobs that still wait
# for a runner on that one run all the same, ahead of those that count. So a job of the queue asks first whether its
# branch is there. It ends as failed, never as passed: nothing can go in by it. Where GitHub gives no clear answer
# within 30 seconds, the job runs.
set -euo pipefail
[ "${GITHUB_EVENT_NAME:-}" = merge_group ] || exit 0
export GIT_TERMINAL_PROMPT=0
# HEAD is asked for too: an answer that names it is a whole answer, so a branch missing from it is really gone.
there=$(timeout 30 git ls-remote "$GITHUB_SERVER_URL/$GITHUB_REPOSITORY" HEAD "$GITHUB_REF" | cut -f2) || exit 0
if grep -qx HEAD <<< "$there" && ! grep -qxF "$GITHUB_REF" <<< "$there"; then
  echo "::error::The merge queue no longer waits for this run: its branch is gone. If the queue made the group anew, look at the newer run."
  exit 1
fi
