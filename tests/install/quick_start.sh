#!/usr/bin/env bash
# Try README.md's Quick start on a bare Ubuntu container, as a newcomer with a normal login (umask 0002).
#
#   bash tests/install/quick_start.sh              # try this checkout's commit (only install.sh's address is replaced)
#   bash tests/install/quick_start.sh --published  # fetch README.md from GitHub's main and replace nothing
#   bash tests/install/quick_start.sh --lines      # print the lines it would run and exit (needs no Docker)
#
# It takes every ```sh block between "## Quick start" and the next "## " from README.md, installs sudo and a user
# with Ubuntu's default login mask, runs all lines in one shell (starting `workroom start` in the background), and
# passes only when its page answers on port 7480. QUICK_START_IMAGE picks another image (default ubuntu:24.04);
# QUICK_START_DOCKER passes extra flags to `docker run`.
#
# What it does not try: loading the AppArmor profile (a container cannot load one), other Linuxes, ARM64, the
# background service (tests/install/service_live.py tries it), or signing in with a real agent program.
set -euo pipefail
IMAGE=${QUICK_START_IMAGE:-ubuntu:24.04}
URL=https://raw.githubusercontent.com/BitmancyLabs/agent-workroom/main/scripts/install.sh
README_URL=https://raw.githubusercontent.com/BitmancyLabs/agent-workroom/main/README.md
src=$(cd "$(dirname "$0")/../.." && pwd)
published=0
lines_only=0
for arg in "$@"; do
  case "$arg" in
    --published) published=1 ;;
    --lines) lines_only=1 ;;
    -h|--help) sed -n '2,14s/^# \{0,1\}//p' "$0"; exit 0 ;;
    *) echo "::error::unknown option: $arg (use --published, --lines or --help)"; exit 2 ;;
  esac
done
work=$(mktemp -d); prep_log=$(mktemp); name=quick-start-$$; started=0
trap '[ "$started" = 1 ] && docker rm -f "$name" >/dev/null 2>&1 || true; rm -rf "$work" "$prep_log"' EXIT
fail() { echo "::error::$*"; exit 1; }
prep() {
  local what=$1; shift
  "$@" >"$prep_log" 2>&1 && return 0
  [ -s "$prep_log" ] && { tail -n 20 "$prep_log" >&2; fail "could not prepare the container: $what (see what it said above)"; }
  fail "could not prepare the container: $what"
}

if [ "$published" = 1 ]; then
  curl -fsSL "$README_URL" -o "$work/README.md" || fail "could not fetch $README_URL"
  readme="$work/README.md"
else
  readme="$src/README.md"
fi

# The lines a person copies: every ```sh block between "## Quick start" and the next "## ".
awk '/^## /{on=($0=="## Quick start")} on&&/^```/{code=($0=="```sh"); next} on&&code' "$readme" > "$work/lines"
count=$({ grep -oF "$URL" "$work/lines" || true; } | wc -l | tr -d ' ')
[ "$count" = 1 ] || fail "the Quick start has to name $URL once (found $count)"
[ "$(tail -n1 "$work/lines")" = "workroom start" ] || fail "the last line of the Quick start is not: workroom start"

if [ "$lines_only" = 1 ]; then
  cat "$work/lines"
  exit 0
fi

command -v docker >/dev/null 2>&1 || fail "Docker is not installed or not on PATH"
timeout 30 docker info >/dev/null 2>&1 || fail "Docker does not answer"

if [ "$published" = 0 ]; then
  git -C "$src" diff --quiet HEAD || fail "this checkout has uncommitted changes; commit them first"
  # This checkout stands in for GitHub: its commit is the branch main of a repository the newcomer can clone.
  git clone -q --bare "file://$src" "$work/repo.git"
  git -C "$work/repo.git" update-ref refs/heads/main "$(git -C "$src" rev-parse HEAD)"
  cp "$src/scripts/install.sh" "$work/install.sh"
fi

{ echo 'set -eo pipefail'
  while IFS= read -r orig; do
    run=$orig
    [ "$published" = 1 ] || run=$(printf '%s\n' "$orig" | sed "s#$URL#file://\$HOME/given/install.sh#")
    printf 'printf "%%s\\n" %q > ~/current-line.txt\nprintf "\\n$ %%s\\n" %q\n%s\n' "$orig" "$orig" "$run"
  done < <(sed '$d' "$work/lines")
  cat <<'IN'
printf '%s\n' 'workroom start' > ~/current-line.txt
printf '\n$ workroom start\n'
workroom start </dev/null > ~/start.txt 2>&1 & pid=$!
for i in $(seq 60); do
  if curl -fsS -o ~/page.html http://127.0.0.1:7480/ 2>/dev/null && grep -qi '<title>' ~/page.html; then echo "The page answers."; exit 0; fi
  kill -0 "$pid" 2>/dev/null || break
  sleep 1
done
cat ~/start.txt; exit 1
IN
} > "$work/lines.sh"

started=1
prep "docker run failed" docker run -d --privileged ${QUICK_START_DOCKER:-} --name "$name" "$IMAGE" sleep infinity
# What every Ubuntu has and its image lacks: sudo and a person. Its package lists go again: a new computer's are old or empty.
prep "apt-get failed" docker exec "$name" bash -ec '
  apt_log=$(mktemp)
  if ! { apt-get update && apt-get install -y sudo; } >"$apt_log" 2>&1; then
    cat "$apt_log"; rm -f "$apt_log"; exit 1
  fi
  rm -rf "$apt_log" /var/lib/apt/lists/*
  echo "APT::Get::Assume-Yes \"true\";" > /etc/apt/apt.conf.d/90yes'
prep "useradd failed" docker exec "$name" bash -ec '
  useradd -m -s /bin/bash newcomer
  echo "newcomer ALL=(ALL) NOPASSWD:ALL" > /etc/sudoers.d/newcomer; chmod 440 /etc/sudoers.d/newcomer
  su - newcomer -c "mkdir ~/given"'
as_newcomer() { timeout "$1" docker exec "$name" su - newcomer -c "$2"; }
prep "reading the newcomer's home failed" as_newcomer 20 'printf %s "$HOME"'
user_home=$(cat "$prep_log")
prep "docker cp failed" docker cp -q "$work/." "$name:$user_home/given/"
prep "chown failed" docker exec "$name" chown -R newcomer:newcomer "$user_home/given"
# A login through su has Ubuntu's own mask; `docker exec -u` has not, and hides what a person meets.
[ "$(as_newcomer 20 umask)" = 0002 ] || fail "the newcomer's mask is not Ubuntu's 0002, so this no longer tries what a person meets"
env_line=""
if [ "$published" = 0 ]; then
  env_line="export WORKROOM_REPO_URL=file://\$HOME/given/repo.git WORKROOM_RELEASES_URL=https://github.com/BitmancyLabs/agent-workroom/releases; "
fi
rc=0
as_newcomer 1560 "${env_line}bash given/lines.sh" || rc=$?
if [ "$rc" != 0 ]; then
  last=$(as_newcomer 20 'cat ~/current-line.txt' 2>/dev/null || true)
  [ -n "$last" ] || last="(before the first line)"
  if [ "$rc" = 124 ]; then
    [ "$last" = "workroom start" ] && { as_newcomer 20 'cat ~/start.txt' 2>/dev/null || true; }
    fail "a line of the Quick start timed out after 1560s: $last (see what it said above)"
  fi
  fail "a line of the Quick start failed (exit $rc): $last (see what it said above)"
fi
echo "The README's Quick start works on a bare $IMAGE."
