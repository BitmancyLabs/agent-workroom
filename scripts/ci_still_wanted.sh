#!/usr/bin/env bash
# End a CI job at once when nobody waits for it any more. When one change falls out of the merge queue, GitHub tests
# those behind it anew on a branch of its own, and deletes the branch it had made before, but the jobs that still wait
# for a runner on that one run all the same, ahead of those that count. So a job of the queue asks first whether its
# branch is there. A full check of a Workroom task (workroom-check/) asks too, and also whether its branch still holds
# the commit it tests: Workroom takes the branch away once the check is over, and pushes the task's next commit there.
# It ends as failed, never as passed: nothing can go in by it. Where GitHub gives no clear answer within 30 seconds,
# the job runs.
set -euo pipefail
case "${GITHUB_EVENT_NAME:-}/${GITHUB_REF:-}" in
  merge_group/*) whose="The merge queue" wanted=$GITHUB_REF fields=2 ;;
  push/refs/heads/workroom-check/*) whose="The task's check" wanted=$GITHUB_SHA$'\t'$GITHUB_REF fields=1,2 ;;
  *) exit 0 ;;
esac
export GIT_TERMINAL_PROMPT=0
# HEAD is asked for too: an answer that names it is a whole answer, so a branch missing from it is really gone.
there=$(timeout 30 git ls-remote "$GITHUB_SERVER_URL/$GITHUB_REPOSITORY" HEAD "$GITHUB_REF") || exit 0
refs=$(cut -f2 <<< "$there") held=$(cut -f"$fields" <<< "$there")
if grep -qx HEAD <<< "$refs" && ! grep -qxF "$wanted" <<< "$held"; then
  echo "::error::$whose no longer waits for this run: its branch is gone or holds a newer commit. Look at the newer run, if there is one."
  exit 1
fi
