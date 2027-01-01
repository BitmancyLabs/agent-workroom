# Install Workroom

What Workroom needs, the ways to install it, and how to keep it running. The short way is in the
[README's Quick start](../README.md#quick-start); what happens the first time you run it is in
[first-run.md](first-run.md). When a step does not work, see [troubleshooting.md](troubleshooting.md).

## What it needs

- Linux on x86-64 or ARM64, with `bwrap` (bubblewrap), `socat` and `git`. On Debian or Ubuntu:
  `sudo apt-get install bubblewrap socat git`; on Fedora: `sudo dnf install bubblewrap socat git`.
  Where the sandbox they make is not wanted, or cannot be had, it can be turned off
  ([agents.md](agents.md#without-a-sandbox)).
- An agent program on your PATH, signed in: Claude Code (`claude`), GitHub Copilot CLI (`copilot`) or Antigravity CLI
  (`agy`). The one found is used with no setting (one signed in before one that is not; `agent.kind` picks another).
  Sign in with the program's own command, or from the page's Accounts. Workroom starts it as it is and never opens its
  sign-in file. With no agent program at all, add a model server of your own or an API key on the page: Workroom
  starts and says so, and nothing runs until one is there.
- To build from source: Rust through [rustup](https://rustup.rs), which fetches the version this repository names by
  itself, `curl`, a C compiler, and `make` for the clone's commands (`curl build-essential` on Debian or Ubuntu,
  `curl gcc make` on Fedora). It takes about 5 to 15 minutes, about 2.5 GB of disk, and at least 4 GB of memory. The
  page is built with Node.js 22.12 or newer: the one on your PATH, or else one the script downloads from nodejs.org,
  checks, and keeps in `~/.cache/workroom` (about 120 MB to download with the page's packages, 600 MB on disk).

`workroom doctor` checks all of that, starts a sandboxed program to be sure, and prints the fix for each problem. On
Ubuntu 24.04 that includes letting bubblewrap make user namespaces. It never runs `sudo` itself: you run the fix, then
the check again. `workroom start` will not start while a check of the machine fails.

`workroom setup` is the same check, then your settings, then "Before you start": a short page that says what an agent
can reach on this machine. No agent starts until it is accepted, in the terminal or on the page, and the acceptance goes
into the record. It asks again when a setting widens what an agent can reach.

## Install it

`scripts/install.sh` (the last line of the first step in the README's Quick start) puts the two programs, `workroom` and
`workroom-fence`, side by side in `~/.local/bin`. It never runs `sudo`, changes no system setting and edits no shell file: when that folder is
not on your PATH it prints the line to add. Run it again to update; your data and settings stay. It takes these
options after `sh -s --` (or after `sh install.sh`):

| Option | What it does |
|---|---|
| `--dir DIR` | Install somewhere else (also `WORKROOM_INSTALL_DIR`) |
| `--version X.Y.Z` | That release, not the newest (also `WORKROOM_VERSION`) |
| `--from-source` | Build from the source even when there is a release; `--ref REF` picks the branch or tag |
| `--archive FILE --sha256sums FILE` | Install an archive you already downloaded, checked against its sums |
| `--service` | Afterwards, run Workroom as a service (`workroom service install`) |
| `--dry-run` | Say what it would do, and do nothing |
| `--uninstall` | Take the programs (and the service) out; your data and settings stay ([Remove Workroom](#remove-workroom)) |
| `--purge-cache` | With `--uninstall`: remove what Workroom was built with too |

With a release, the script downloads this machine's archive and the release's `SHA256SUMS`, and installs nothing
unless they match. It builds the source only when the releases page says there is no release, or with
`--from-source`; when it cannot tell, it stops. It installs only into a folder that is yours and that nobody else can
write in, and makes its own folders so. On Ubuntu, Debian and Fedora you have a group of your own, with your name and
nobody else in it: a folder that only this group can write in counts as yours alone. When the script cannot make sure
of that, it refuses the folder and prints the command that closes it (`chmod go-w`). The same by hand,
for version `X.Y.Z` on x86-64 (`aarch64` for ARM64), with the
[releases page](https://github.com/BitmancyLabs/agent-workroom/releases):

```
curl -LO https://github.com/BitmancyLabs/agent-workroom/releases/download/vX.Y.Z/workroom-X.Y.Z-x86_64-linux.tar.gz
curl -LO https://github.com/BitmancyLabs/agent-workroom/releases/download/vX.Y.Z/SHA256SUMS
sha256sum --check --ignore-missing SHA256SUMS
gh attestation verify workroom-X.Y.Z-x86_64-linux.tar.gz --repo BitmancyLabs/agent-workroom   # optional, needs gh
gh attestation verify workroom-X.Y.Z-x86_64-linux.tar.gz --repo BitmancyLabs/agent-workroom --predicate-type https://cyclonedx.org/bom   # optional: the signed list of crates
tar -xzf workroom-X.Y.Z-x86_64-linux.tar.gz
workroom-X.Y.Z-x86_64-linux/workroom setup
```

Keep `workroom` and `workroom-fence` in the same folder: the first starts the second from beside itself. A checksum
from the same place as the archive shows that the download is whole, not who made it; the signed statements
(`gh attestation verify`) show that GitHub's release workflow built it from this repository.

To read the script before running it, download it first:
`curl -fsSLO https://raw.githubusercontent.com/BitmancyLabs/agent-workroom/main/scripts/install.sh`, then `sh install.sh`.

## Or build it from source

```
git clone https://github.com/BitmancyLabs/agent-workroom
cd agent-workroom
make install
```

`make install` builds the programs (a few minutes the first time) and copies them to `~/.local/bin`
(`make install BINDIR=DIR` for another folder), so that the next build in the clone does not change what runs. Then
`workroom setup` and `workroom start` as above. `make run` builds and starts in one step, from the clone itself
(`target/release/workroom`); end it with Ctrl-C.

## Run it as a service

`workroom start` runs until you press Ctrl-C or close the terminal. To keep the page there, start it with your login,
and have it come back by itself after a crash, make it a systemd user service:

```
workroom service install
```

It runs `workroom doctor`'s checks first and installs nothing that would not start, then writes
`~/.config/systemd/user/workroom.service`, starts it, waits until the page answers, and prints its address. The
service runs the program you installed it from, with your PATH (where the agent programs are found) and any
`WORKROOM_*` variable set in that shell; the settings file is read as usual. Run `workroom service install` again
after you change either: it writes the unit again and restarts the service.

A user service stops when you log out, unless lingering is on for you. To keep Workroom running while you are logged
out, and start it at boot, run once (Workroom never runs `sudo` itself; `service install` and `doctor` remind you):

```
sudo loginctl enable-linger $USER
```

| Command | What it does |
|---|---|
| `workroom service status` | Whether it runs, is started at login, lingers, and whether the page answers |
| `workroom service logs [-f]` | What it printed (from the journal) |
| `workroom service restart` | After an update. It waits for running checks and other long commands first (below) |
| `workroom service restart --now` | Restart at once and cut what runs, for when something is broken |
| `workroom service stop` / `start` | Stop it or start it, until the next login. A stop does not wait for anything |
| `workroom service uninstall` | Stop it and remove the unit; your data and settings stay |
| `workroom service install --dry-run` | Print the unit it would write, and do nothing |

**A restart waits for running commands, not for turns.** After `workroom service restart` (or `service install` over a
service that runs, or **Restart Workroom** on the page) no new turn starts and no new command that takes long. Checks
and other long commands that run then come to their end, and Workroom restarts as soon as none is left, or after 10
minutes at most (`restart.wait_minutes`; `--wait MINUTES` or `--at-most MINUTES` for one restart). A command that
an earlier restart cut is waited for longer the next time, until it has ended by itself (an hour from its start at
the most), so that a check longer than the wait still comes to an end where updates are frequent. No new turn or long
command starts in that time either; `--at-most` and `--now` hold all the same. A turn is not
waited for: one that still runs is cut, the task and its agent are told so, its work so far is kept, and it goes on by
itself after the restart, however often that happens. A command that was cut would begin again from its start, which
is why those are waited for. What would have started meanwhile is kept and starts after it, except a check that an
agent asked for itself: its agent is told, and asks again. The command and the page say what is waited for; the page
also has **Restart now** and **Don't restart**. `systemctl --user restart workroom` does not wait: use the command
above.

With `host` set to an address other machines reach, choose the page password first (`workroom password set`):
`service install` refuses until there is one, since a service would print the one-time setup link into the journal,
where you would not see it.

Each takes `--name NAME` for a second service, such as one with another data folder and port. Without systemd's user
manager (in most containers, and WSL without systemd), `service install` says so and changes nothing; run
`workroom start` in a terminal there, or in tmux or screen. The page's **Restart Workroom** button works the same in a
service: the program starts again in place.

## Remove Workroom

```
curl -fsSL https://raw.githubusercontent.com/BitmancyLabs/agent-workroom/main/scripts/install.sh | sh -s -- --uninstall
```

It takes the two programs out, and the service `workroom` if you have it. Then it says what stays, how big each part is,
and the command that removes it:

- **Your data and settings**, in `~/.local/share/workroom` and `~/.config/workroom`. The script never removes these. Where
  one of the two is a link, it says where the link leads, and the command removes the folder there too. It does not look
  for a data folder or settings file you put elsewhere (`home`, `WORKROOM_HOME`, `WORKROOM_CONFIG`).
- **What Workroom was built with**, in `~/.cache/workroom`, when the script built it from the source: the source with all
  that was compiled in it, and the Node.js it downloaded. None of your data is in it; it only makes the next update
  faster. `--uninstall --purge-cache` removes it too, except behind a link (also where `~/.cache` is one) or in another
  user's folder: that is named and left. Where the source or the Node.js in there is itself a link, such as to a clone of
  yours, it says where the link leads, leaves that folder alone, and prints a command for the link only.

With `--dry-run` it says what it would do, and does nothing. A clone you made yourself stays: remove it as any folder. So
do the downloads that Rust and npm keep for all your projects (`~/.cargo`, `~/.rustup`, `~/.npm`).
