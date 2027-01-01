#!/bin/sh
# Build the page's program, crates/workroom/web/ui.js and the files beside it, from crates/workroom/web-app. The Rust
# build puts them into `workroom`; git does not keep them. When they are already what the source makes, it does nothing.
#
# It needs Node.js with npm. A fitting one on PATH is used. When there is none, it downloads the one pinned below from
# nodejs.org, checks it against its sum before anything of it is unpacked, and keeps it for the next time in
# ~/.cache/workroom. The page's packages are the ones package-lock.json pins; none of them runs a script of its own.
# It never runs sudo and changes nothing outside this folder and that cache.
#
# usage: scripts/build_page.sh [--packages | --types | --fresh | --dry-run]
#   --packages   fetch the page's packages and build nothing (make web-deps)
#   --types      check the page's types and build it, also when it is up to date (make web)
#   --fresh      build nothing: end with 0 when the page is built and up to date, else with 1
#   --dry-run    say what would be done, and do nothing
# WORKROOM_NODE_URL: another https:// address with nodejs.org's folders; what comes from it has to have the same sums.
set -eu
# The Node.js kept here is run again later: nobody else may write in it, whatever the shell's own mask says.
umask go-w
# npm's advice to install a newer npm is not for this one.
export npm_config_update_notifier=false

# To move to a newer Node.js 22: its version, and the lines of its SHASUMS256.txt for the two archives.
NODE=v22.24.0
NODE_x86_64=041b90ba23e6cdf953295aa9eb437e4eba1e161eb492d52b63c1860ae428a463
NODE_aarch64=c43161714546e5d65752727747aa2cec49248b03429bc26d406a8c1b097cee85
NODE_URL=${WORKROOM_NODE_URL:-https://nodejs.org/dist}

say() { printf '%s\n' "$*"; }
die() { printf 'build_page: %s\n' "$*" >&2; exit 1; }

DO=build
case ${1:-} in
"") ;;
--packages) DO=packages ;;
--types) DO=types ;;
--fresh) DO=fresh ;;
--dry-run) DO=dry ;;
*) sed -n 's/^# \{0,1\}//; /^usage:/,/^  --dry-run/p' "$0" >&2; exit 2 ;;
esac

top=$(cd "$(dirname "$0")/.." && pwd)
crate=$top/crates/workroom
app=$crate/web-app
# Workroom's folder in the place an XDG variable names, or else in HOME. One that is no whole path counts as not set, as
# the XDG rules say; with no such HOME either, there is none. The same function is in scripts/install.sh and
# scripts/build_page.sh: change both.
our_folder() { # XDG_VALUE PLACE_IN_HOME
	case $1 in /*) printf '%s\n' "${1%/}/workroom"; return ;; esac
	case ${HOME:-} in /*) printf '%s\n' "${HOME%/}/$2/workroom" ;; esac
}
CACHE=$(our_folder "${XDG_CACHE_HOME:-}" .cache)

# Is the built page there, whole, and made from the source as it is now? The build wrote down last what it read and what
# it wrote (ui-source.txt).
fresh() {
	built="web/ui.js web/ui-pages.js web/ui-graph.js web/ui.css web/ui-licences.txt"
	for f in $built web/ui-source.txt; do [ -f "$crate/$f" ] || return 1; done
	# shellcheck disable=SC2086
	now=$(cd "$crate" && find web-app web/design $built -name node_modules -prune -o -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum)
	[ "$now" = "$(cat "$crate/web/ui-source.txt")" ]
}

# Can this Node.js build the page? What the page's build tool, vite, asks for: 22.12 or newer.
fits() { # NODE
	v=$("$1" --version 2>/dev/null) || return 1
	v=${v#v}; major=${v%%.*}; rest=${v#*.}; minor=${rest%%.*}
	case $major$minor in "" | *[!0-9]*) return 1 ;; esac
	[ "$major" -gt 22 ] || { [ "$major" -eq 22 ] && [ "$minor" -ge 12 ]; }
}

fetch() { # URL FILE
	case $1 in https://*) ;; *) die "Node.js is only downloaded over https, not from $1" ;; esac
	if command -v curl >/dev/null 2>&1; then
		curl --proto '=https' --proto-redir '=https' --tlsv1.2 -fsSL --retry 3 -o "$2" "$1"
	elif command -v wget >/dev/null 2>&1; then
		wget --max-redirect=0 --secure-protocol=TLSv1_2 -q -O "$2" "$1"
	else
		die "neither curl nor wget is here to download Node.js with"
	fi
}

# Is the group of FOLDER nobody's but this user's? On Ubuntu, Debian and Fedora each user has a group of their own, which
# may write in the folders they make. It is that only when it is their first group, has their name, no other member, and
# is nobody else's first group; what cannot be looked up is a no, and so is an access list (the + of ls), which may let
# anyone in. The same function is in scripts/install.sh and scripts/build_page.sh: change both.
own_group() { # FOLDER
	ls --version >/dev/null 2>&1 || return 1 # BusyBox's, which never shows that +
	me=$(id -un) && users=$(getent passwd) && groups=$(getent group) && listed=$(ls -ldL "$1") || return 1
	case $listed in ??????????+*) return 1 ;; esac
	gid=$(printf '%s\n' "$users" | while IFS=: read -r name _ _ g _; do [ "$name" != "$me" ] || printf '%s\n' "$g"; done)
	[ -n "$gid" ] && [ -n "$(find -H "$1" -maxdepth 0 -gid "$gid" 2>/dev/null)" ] || return 1
	printf '%s\n' "$users" | while IFS=: read -r name _ _ g _; do
		[ "$g" != "$gid" ] || [ "$name" = "$me" ] || exit 1
	done || return 1
	printf '%s\n' "$groups" | {
		found=
		while IFS=: read -r name _ g members; do
			[ "$g" = "$gid" ] || continue
			[ "$name" = "$me" ] || exit 1
			case $members in "" | "$me") found=1 ;; *) exit 1 ;; esac
		done
		[ -n "$found" ]
	}
}

# A program here is run as you: the folder has to be yours, and closed to others.
only_ours() { # FOLDER
	[ -d "$1" ] || return 0
	[ -O "$1" ] || die "$1 belongs to someone else, so no Node.js in it is used. $BY_HAND"
	[ -n "$(find -H "$1" -maxdepth 0 \( -perm -0002 -o -perm -0020 \))" ] || return 0
	if [ -n "$(find -H "$1" -maxdepth 0 -perm -0002)" ] || ! own_group "$1"; then
		die "others can write in $1, so no Node.js in it is used. Close it to them, then run this again: chmod go-w \"$1\". Or: $BY_HAND"
	fi
}

BY_HAND="Install Node.js 22.12 or newer with npm yourself, then run this again"

# Put a fitting Node.js first on PATH: the one there, the one kept from before, or a download.
need_node() {
	if command -v npm >/dev/null 2>&1 && fits node; then return; fi
	case $(uname -m) in
	x86_64 | amd64) arch=x64 sum=$NODE_x86_64 ;;
	aarch64 | arm64) arch=arm64 sum=$NODE_aarch64 ;;
	*) die "there is no Node.js to download for $(uname -m). $BY_HAND" ;;
	esac
	name=node-$NODE-linux-$arch
	[ -n "$CACHE" ] || die "no folder to keep Node.js in: HOME is not set, or is no whole path"
	only_ours "$CACHE"
	only_ours "$CACHE/$name"
	if [ ! -x "$CACHE/$name/bin/node" ]; then
		if [ "$DO" = dry ]; then say "  would download $NODE_URL/$NODE/$name.tar.gz (57 MB), check it, and keep it in $CACHE/$name"; return; fi
		command -v sha256sum >/dev/null 2>&1 || die "sha256sum is missing, so Node.js cannot be checked"
		say "Downloading Node.js ${NODE#v} to build the page with (57 MB; none that fits is on PATH)"
		mkdir -p "$CACHE"
		TMP=$(mktemp -d "$CACHE/.node.XXXXXX")
		trap 'rm -rf "$TMP"' EXIT
		trap 'exit 1' HUP INT TERM
		fetch "$NODE_URL/$NODE/$name.tar.gz" "$TMP/node.tar.gz" || die "Node.js could not be downloaded. $BY_HAND"
		got=$(sha256sum "$TMP/node.tar.gz" | cut -d' ' -f1)
		[ "$got" = "$sum" ] || die "the Node.js that came is not the one expected (sum $got, not $sum): it was not used"
		# As root, tar would give the files to the user ids the archive names.
		tar --no-same-owner --no-same-permissions -xzf "$TMP/node.tar.gz" -C "$TMP"
		"$TMP/$name/bin/node" --version >/dev/null 2>&1 || die "nodejs.org's Node.js does not run on this Linux. $BY_HAND"
		# Another run may have put it there meanwhile: then that one is used.
		mv -T "$TMP/$name" "$CACHE/$name" 2>/dev/null || [ -x "$CACHE/$name/bin/node" ] || die "Node.js could not be put in $CACHE"
		rm -rf "$TMP"
	fi
	PATH=$CACHE/$name/bin:$PATH
	export PATH
}

# `npm ci` runs again only when package-lock.json or Node's version changed since the last one here (a stamp in
# node_modules, which `npm ci` empties first). Remove node_modules to make it run.
packages() {
	stamp=$app/node_modules/.workroom-installed
	want="$(sha256sum <"$app/package-lock.json" | cut -c1-64) $(node --version)"
	if [ -f "$stamp" ] && [ "$(cat "$stamp")" = "$want" ]; then
		say "The page's packages are what package-lock.json says already (npm ci not run)"
	else
		(cd "$app" && npm ci --ignore-scripts --no-audit --no-fund) || die "the page's packages could not be fetched"
		printf '%s\n' "$want" >"$stamp"
	fi
}

case $DO in
fresh) fresh; exit ;;
packages) need_node; packages; exit ;;
esac
if [ "$DO" != types ] && fresh; then say "The page is built and up to date"; exit 0; fi
need_node
if [ "$DO" = dry ]; then say "  would fetch the page's packages (npm ci) and build the page in $app"; exit 0; fi
packages
if [ "$DO" = types ]; then (cd "$app" && npx tsc -p .) || die "the page's types do not hold"; fi
(cd "$app" && npm run build) || die "the page could not be built"
fresh || die "the page was built, but its source changed meanwhile: run this again"
