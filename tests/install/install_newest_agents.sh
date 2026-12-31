#!/usr/bin/env bash
# Install the newest agent programs into DIR, each its maker's own way, for tests/install/newest_agents.py.
#
#     tests/install/install_newest_agents.sh DIR
#
# DIR is a new or an empty folder, not under /tmp, which an agent's sandbox replaces. Each installer runs with a home folder
# inside DIR and none of your variables but PATH: your own sign-ins and keys are not used. One that fails is named; exit 1 then.
# Standard output is one line that puts what was installed on PATH; all else goes to standard error.
set -uo pipefail
[ $# = 1 ] && [ -n "$1" ] || { sed -n '2,8s/^# \{0,1\}//p' "$0" >&2; exit 2; }
mkdir -p -- "$1" && dir=$(cd -- "$1" && pwd -P) || exit 2
[ -z "$(ls -A -- "$dir")" ] || { echo "$dir is not empty: name a new folder" >&2; exit 2; }
mkdir "$dir/home" "$dir/tmp" || exit 2

failed=()
try() {
  local what=$1; shift
  echo "== $what" >&2
  (cd "$dir/home" && env -i PATH="$dir/bin:$dir/home/.local/bin:$PATH" HOME="$dir/home" TMPDIR="$dir/tmp" LANG=C.UTF-8 \
    timeout 900 "$@") >&2 </dev/null || { echo "FAILED: $what" >&2; failed+=("$what"); }
}
for package in @anthropic-ai/claude-code @github/copilot @earendil-works/pi-coding-agent pi-acp; do
  try "$package" npm install -g --prefix "$dir" "$package"
done
for url in https://antigravity.google/cli/install.sh https://hermes-agent.nousresearch.com/install.sh; do
  # shellcheck disable=SC2016 # $1 is the inner shell's
  try "$url" bash -c 'set -o pipefail; curl -fsSL "$1" | bash' install "$url"
done

printf 'export PATH=%q:%q:"$PATH"\n' "$dir/bin" "$dir/home/.local/bin"
[ ${#failed[@]} = 0 ] || { echo "not installed: ${failed[*]}" >&2; exit 1; }
