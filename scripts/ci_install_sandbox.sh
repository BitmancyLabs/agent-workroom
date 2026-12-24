#!/usr/bin/env bash
# For CI's runners: install bubblewrap and socat, and let unprivileged programs make user namespaces, which bubblewrap
# needs (Ubuntu 24.04 forbids it by default).
#
# A runner's package sources include mirrors besides Ubuntu's, such as packages.microsoft.com. One of them refusing
# requests for a few minutes made `apt-get update` fail jobs that need nothing from it, here and in Playwright's own
# `install --with-deps`, which runs after this in the same job and has no retries. So the sources that point there are
# removed first: nothing CI installs comes from them. The update is still tried three times; if it still fails, the
# install goes ahead with the lists that were read, and fails by itself when Ubuntu's are among the missing.
#
# Each download has a limit of its own. apt once lost the near mirror, went on to the far one and stood still there for
# twenty minutes, until the job's own limit ended it before a single test had run; apt's own time limits did not see it.
# A slow mirror that still moves has needed 101 seconds, so a try gets 150. The packages are downloaded first and
# installed after that, with no network, so that the limit never ends dpkg halfway.
set -euo pipefail
LIMIT="${CI_APT_SECONDS:-150}"
PAUSE="${CI_APT_PAUSE:-20}"

# Runs apt-get up to three times, each for at most LIMIT seconds. `timeout` runs as root too: it could not end apt else.
try_apt() {
  local try
  for try in 1 2 3; do
    if sudo timeout -k 5 "$LIMIT" apt-get "$@"; then return 0; fi
    echo "::warning::apt-get $1 failed or took more than $LIMIT seconds (try $try of 3)"
    if [ "$try" -lt 3 ]; then sleep "$PAUSE"; fi
  done
  return 1
}

for f in /etc/apt/sources.list.d/*; do
  if [ -f "$f" ] && grep -q 'packages\.microsoft\.com' "$f"; then
    echo "Not reading $f: CI needs nothing from packages.microsoft.com"
    sudo rm -f "$f"
  fi
done
try_apt update -q || true
try_apt install -y -q --download-only bubblewrap socat
sudo apt-get install -y -q --no-download bubblewrap socat
if [ -e /proc/sys/kernel/apparmor_restrict_unprivileged_userns ]; then
  sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0
fi
