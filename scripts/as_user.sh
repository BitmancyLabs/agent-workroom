#!/bin/sh
# Run the tests that start a sandbox as an ordinary user, where this shell is root.
#
# A sandbox makes a user namespace. In a container whose shell is root (a cloud workspace, an image for CI) root is
# often not allowed to: bubblewrap ends with "setting up uid map: Operation not permitted", while an ordinary user of
# the same container may. Every Workroom the flow and page tests start then says that Claude Code can't run commands,
# and the tests end at their first start. This copies what the tests read into a new folder that an ordinary user
# owns and runs the command there as that user, with a clean environment and a home of its own:
#
#   scripts/as_user.sh python3 crates/workroom/tests/flow.py target/debug/workroom --only review_example
#   scripts/as_user.sh node crates/workroom/tests/pages-board.mjs target/debug/workroom
#   scripts/as_user.sh                 (the whole flow test, four parts at a time)
#
# Build first (`cargo build --workspace`): nothing is built here, and the two programs are taken from
# ${CARGO_TARGET_DIR:-target}/debug and put at target/debug of the copy, which is the path to name.
# Where this shell is not root the command runs where it is, as it is.
#
# AS_USER=NAME        the user to run as (default: the user with the id 1000)
# AS_USER_KEEP=1      leave the copy where it is afterwards, and say where
#
# Do not run the same flow part twice at once on one machine: `memory_watch` finds its commands by name.
set -eu

cd "$(dirname "$0")/.."
[ "$#" -gt 0 ] || set -- python3 crates/workroom/tests/flow.py target/debug/workroom --jobs 4

if [ "$(id -u)" != 0 ]; then
    exec "$@"
fi

user=${AS_USER:-$(getent passwd 1000 | cut -d: -f1)}
if [ -z "$user" ] || ! id "$user" >/dev/null 2>&1; then
    echo "as_user: this machine has no ordinary user to run as${AS_USER:+ (no user $AS_USER)}." >&2
    echo "as_user: make one (useradd --create-home NAME) and name it with AS_USER=NAME." >&2
    exit 2
fi
if [ "$(id -u "$user")" = 0 ]; then
    echo "as_user: $user is root too; name an ordinary user with AS_USER=NAME." >&2
    exit 2
fi
command -v setpriv >/dev/null 2>&1 || {
    echo "as_user: setpriv (of util-linux) is needed to change the user and was not found." >&2
    exit 2
}
built=${CARGO_TARGET_DIR:-target}/debug
for program in workroom workroom-fence; do
    [ -x "$built/$program" ] || {
        echo "as_user: $built/$program is not built yet: run cargo build --workspace first." >&2
        exit 2
    }
done

# In /var/tmp, where the tests keep their data: on one disk with it, a test Workroom keeps its two programs under a
# second name and copies nothing (`programs.rs`).
copy=$(mktemp -d /var/tmp/workroom-as-user.XXXXXX)
ended() {
    code=$?
    if [ -n "${AS_USER_KEEP:-}" ]; then
        echo "as_user: the copy stays at $copy" >&2
    else
        rm -rf "$copy"
    fi
    exit "$code"
}
trap ended EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

mkdir -p "$copy/target/debug" "$copy/home"
# A home with something in it, as a person's has: a test of what an agent sees of the home looks for a name from it.
echo "The home of the user these tests ran as, made by scripts/as_user.sh." > "$copy/home/made-by-as-user.txt"
# Everything the tests read, without what a build left in it.
tar -cf - --exclude=target --exclude=.git \
    crates scripts tests docs Makefile Cargo.toml Cargo.lock | tar -xf - -C "$copy"
cp "$built/workroom" "$built/workroom-fence" "$copy/target/debug/"
chown -R "$user:" "$copy"

# What the tests are steered by, and where a browser and Node's packages are found; nothing else of root's shell.
# Each goes in front of the command as a NAME=value word of `env`.
for name in LANG LC_ALL TERM CI NODE_PATH PLAYWRIGHT_BROWSERS_PATH \
    FLOW_PART_LIMIT FLOW_JOBS FLOW_SHARD PAGE_JOBS PAGE_SHARD; do
    eval "is_set=\${$name+yes}"
    if [ -n "$is_set" ]; then
        eval "value=\$$name"
        set -- "$name=$value" "$@"
    fi
done

cd "$copy"
setpriv --reuid="$user" --regid="$(id -g "$user")" --init-groups \
    env -i PATH="$PATH" HOME="$copy/home" USER="$user" LOGNAME="$user" "$@"
