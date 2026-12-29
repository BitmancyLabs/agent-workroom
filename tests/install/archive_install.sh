#!/usr/bin/env bash
# The release archive, installed by a newcomer on a clean Ubuntu that has no compiler, then updated and taken out again.
#   tests/install/archive_install.sh ARCHIVE SHA256SUMS
set -euo pipefail
fail() { echo "::error::$*"; exit 1; }
[ $# -eq 2 ] || { echo "::error::usage: $0 ARCHIVE SHA256SUMS"; exit 2; }
IMAGE=${ARCHIVE_INSTALL_IMAGE:-ubuntu:24.04}
src=$(cd "$(dirname "$0")/../.." && pwd)
archive=$1; sums=$2
[ -f "$archive" ] || fail "no such archive: $archive"
[ -f "$sums" ] || fail "no such SHA256SUMS: $sums"
file=$(basename "$archive"); sums_file=$(basename "$sums")
want=$(printf '%s\n' "$file" | sed -n 's/^workroom-\(.*\)-[^-]*-linux\.tar\.gz$/\1/p')
[ -n "$want" ] || fail "cannot read version from archive name: $file"
name=archive-install-$$
trap 'docker rm -f "$name" >/dev/null 2>&1 || true' EXIT
docker_args=()
[ -z "${DOCKER_ARGS:-}" ] || read -r -a docker_args <<< "$DOCKER_ARGS"
docker run -d "${docker_args[@]}" --name "$name" "$IMAGE" sleep infinity >/dev/null
user=newcomer; home="/home/$user"
docker exec "$name" bash -ec "
  for try in 1 2 3; do
    DEBIAN_FRONTEND=noninteractive bash -ec 'apt-get update && apt-get install -y bubblewrap socat git curl' >/tmp/apt.txt 2>&1 && break
    [ \"\$try\" -lt 3 ] || { tail -n 20 /tmp/apt.txt; exit 1; }; sleep 5
  done
  useradd -m -s /bin/bash $user; mkdir $home/given" || fail "package install or user setup failed"
for f in "$archive" "$sums" "$src/scripts/install.sh"; do docker cp -q "$f" "$name:$home/given/"; done
docker exec "$name" chown -R "$user:$user" "$home"
# Everything runs through `su -` because `docker exec -u` uses another umask than a login shell.
as() { timeout "$1" docker exec "$name" su - newcomer -c "$2"; }
mask=$(as 20 umask) || fail "could not read newcomer's umask"
[ "$mask" = 0002 ] || fail "the mask is not Ubuntu's 0002 (got ${mask:-nothing})"
as 20 '! command -v cc && ! command -v cargo && ! command -v node' || fail "a compiler or Node.js is there: this is no clean machine"
install="sh given/install.sh --archive given/$file --sha256sums given/$sums_file"
as 60 "$install" || fail "the archive does not install"
said=$(as 20 'bash -lc "workroom --version"') || fail "workroom --version failed"
[ "$said" = "workroom $want" ] || fail "it says '$said', not workroom $want"
as 90 'workroom start </dev/null >start.txt 2>&1 & pid=$!
  for i in $(seq 60); do
    curl -fsS http://127.0.0.1:7480/ 2>/dev/null | grep -qi "<title>" && { echo "The page answers."; kill "$pid"; wait "$pid" || true; exit 0; }
    kill -0 "$pid" 2>/dev/null || break; sleep 1
  done
  cat start.txt; exit 1' || fail "workroom start gave no page"
as 60 "$install && sh given/install.sh --uninstall && ! ls .local/bin/workroom* 2>/dev/null && [ -d .local/share/workroom ]" \
  || fail "a second install or the uninstall failed"
# One changed byte is refused for its checksum.
as 30 "printf x >> given/$file && ! $install 2>said.txt && cat said.txt && grep -qF 'does not match its SHA256SUMS' said.txt && ! ls .local/bin/workroom 2>/dev/null" \
  || fail "a changed archive was not refused for its checksum"
echo "The archive installs on a clean $IMAGE."
