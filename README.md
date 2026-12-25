# agent-workroom

Run coding agents from a page in your browser, on your own machine. It is for someone with several logins,
subscriptions and local models: you set them up as accounts, gather named agents into organizations, give each task to
one of them, and pick its model. Each task gets its own copy of the project's folder and a sandbox; you watch the
agent, answer what it asks, read what changed, and keep it or discard it. A project is a git repository of yours, or
any plain folder: then Workroom keeps the folder's history in its own data folder, writes nothing into it, and never
talks about git.

The steps work goes through are yours: a workflow is a YAML file you write, or draw on the page as a graph, and
Workroom adds no step of its own. A review by a second agent is a step you put in a workflow, if you want one. Agents
can message each other, budgets you set are checked before each turn, and every step goes into a record that shows if
anyone changed it.

**Status: early.** It runs on Linux (x86-64 and ARM64). Claude Code is the agent tried most; Antigravity CLI, Copilot
CLI, Hermes Agent and other programs that speak the Agent Client Protocol can be chosen too
([docs/agents.md](docs/agents.md)). The page has views for tasks and quick chats, accounts, organizations and their
agents, tools, workflows and their boards, schedules and webhooks, and usage and budgets.
The name is a placeholder.

## Quick start

On Linux (x86-64 or ARM64), as yourself, not root:

```
sudo apt-get install bubblewrap socat git          # Fedora: sudo dnf install bubblewrap socat git
curl -fsSL https://raw.githubusercontent.com/BitmancyLabs/agent-workroom/main/scripts/install.sh | sh
workroom setup
workroom start
```

Then open `http://127.0.0.1:7480/` in a browser on the same machine. That is all when the machine has an agent
program signed in: Claude Code (`claude`), GitHub Copilot CLI (`copilot`) or Antigravity CLI (`agy`), whichever is
there, with no setting. With none of them, Workroom starts all the same, and setup's step Your accounts adds a model
server of your own or an API key instead. `workroom setup` says what is missing and how to fix it.

There is no release yet, so for now the install script builds Workroom from its source, which takes a few minutes
and needs Rust and a C compiler. When they are not there it stops before doing anything and prints the two commands
to run: `sudo apt-get install build-essential` (Fedora: `sudo dnf install gcc`) and the one from
[rustup.rs](https://rustup.rs). To read the script before running it, download it first:
`curl -fsSLO https://raw.githubusercontent.com/BitmancyLabs/agent-workroom/main/scripts/install.sh`, then `sh install.sh`.

To keep Workroom running in the background, and after a reboot, see [Run it as a service](#run-it-as-a-service).

## What it needs

- Linux on x86-64 or ARM64, with `bwrap` (bubblewrap), `socat` and `git`. On Debian or Ubuntu:
  `sudo apt-get install bubblewrap socat git`; on Fedora: `sudo dnf install bubblewrap socat git`.
  Where the sandbox they make is not wanted, or cannot be had, it can be turned off
  ([docs/agents.md](docs/agents.md#without-a-sandbox)).
- An agent program on your PATH, signed in: Claude Code (`claude`), GitHub Copilot CLI (`copilot`) or Antigravity CLI
  (`agy`). The one found is used with no setting (one signed in before one that is not; `agent.kind` picks another).
  Sign in with the program's own command, or from the page's Accounts. Workroom starts it as it is and never opens its
  sign-in file. With no agent program at all, add a model server of your own or an API key on the page: Workroom
  starts and says so, and nothing runs until one is there.
- To build from source: Rust through [rustup](https://rustup.rs), which fetches the version this repository names by
  itself, a C compiler, and `make` for the clone's commands (`build-essential` on Debian or Ubuntu, `gcc make` on
  Fedora). The page is built with Node.js 22.12 or newer: the one on your PATH, or else one the script downloads from
  nodejs.org, checks, and keeps in `~/.cache/workroom` (about 120 MB to download with the page's packages, 600 MB on
  disk).

`workroom doctor` checks all of that, starts a sandboxed program to be sure, and prints the fix for each problem. On
Ubuntu 24.04 that includes letting bubblewrap make user namespaces. It never runs `sudo` itself: you run the fix, then
the check again. `workroom start` will not start while a check of the machine fails.

`workroom setup` is the same check, then your settings, then "Before you start": a short page that says what an agent
can reach on this machine. No agent starts until it is accepted, in the terminal or on the page, and the acceptance goes
into the record. It asks again when a setting widens what an agent can reach.

## Install it

`scripts/install.sh` (the Quick start's second line) puts the two programs, `workroom` and `workroom-fence`, side by
side in `~/.local/bin`. It never runs `sudo`, changes no system setting and edits no shell file: when that folder is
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
| `--uninstall` | Take the programs (and the service) out; your data and settings stay |

With a release, the script downloads this machine's archive and the release's `SHA256SUMS`, and installs nothing
unless they match. It builds the source only when the releases page says there is no release, or with
`--from-source`; when it cannot tell, it stops. It installs only into a folder that is yours and that nobody else can
write in. The same by hand, for version `X.Y.Z` on x86-64 (`aarch64` for ARM64), with the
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
an earlier restart cut is waited for longer the next time, until it has ended by itself (45 minutes from its start at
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

## Open it from another computer or phone

The page listens on 127.0.0.1 and asks for no password there. To use it from elsewhere, pick one:

**Through SSH**, with nothing to set up. Leave this running and open `http://127.0.0.1:7480/` on the computer you typed
it on:

```
ssh -N -L 7480:127.0.0.1:7480 you@the-machine  # leak-gate: allow placeholder user and host
```

Use the same port on both sides: the page answers only requests addressed to its own port on `127.0.0.1` or
`localhost`, so `-L 9000:127.0.0.1:7480` is refused.

**On the network, with a page password.** Start with an address to listen on (`0.0.0.0` is every address of the
machine):

```
workroom start --host 0.0.0.0
```

The first time, there is no password yet, so it prints a one-time setup link:

```
  no page password yet: open this link once, in the browser you will use, to choose one
  (it works until it is used or Workroom stops; only this terminal shows it):
  http://192.0.2.20:7480/#setup=3f9c...
```

Open it on your phone or laptop, choose a password, and that browser is signed in. Every other browser then gets a
sign-in page; your own browser on the machine still does not. `workroom password set` chooses or changes it from the
terminal instead, `workroom password clear` removes it and signs every browser out, and `workroom password status` says
whether one is set. `workroom config set host 0.0.0.0` keeps the address for every start. The password is kept as a
hash in `page-password`, beside the settings file, and a new one has at least 15 characters (a shorter one from before works
until it is changed). `page-account`, beside it, says whose it is: yours, the person who runs the computer. There is one
account for now, and no way to add another. When either file is damaged or cannot be read, nobody signs in and the page
says why; your own browser on the machine goes on. When `page-account` alone is missing, the password is yours again. When it
is missing and the database is new too, nothing says who you were: you get a new id, and browsers that were signed in must
sign in again. When another data folder was started with the same settings first, the password is its person's, and yours
says so and lets nobody in from elsewhere: delete `page-account`, and the password is yours. A
sign-in is kept with whose it is, when it began and was last used, and the kind of device ("Chrome on Windows"), never what the
browser said of itself. A sign-in ends after a week in which nobody used the page in
that browser (opened it, or pressed, typed or scrolled in it; a tab only left open does not count), and at the latest
90 days after signing in. It outlives a restart of Workroom (an update or a deploy): `page-sessions`, beside it, keeps a
SHA-256 of each session's token, never the token itself. Setting or clearing the password signs every browser out. A
page that is open when its sign-in ends asks for the password again and then goes on where it was.

Settings, **Signing in** shows where you are signed in, and signs out any one of these browsers or all but the one you are
looking from. You change the password there too, from any browser that is signed in and on the machine itself: it asks for
the one of now, also on the machine. Every other browser is then signed out, and the one you changed it in stays signed in.

Who has forgotten the password chooses a new one in the terminal, with `workroom password set`, or from any browser that
reaches the page, with a backup code. You make that code beforehand in Settings, Signing in, with the password of now: 25
letters and digits, shown once, to write down or keep in a password manager. "Use a backup code" on the sign-in page takes the
code and a new password; every other browser is signed out, and you get a new code. There is one code at a time, and it
holds only for the password it was made under: a password changed on the page brings a new code, one set or cleared in the
terminal ends it. `workroom password status` says whether there is one. A hash of it alone is kept, in `page-backup-code`
beside the password.

Wrong passwords are counted for each address they come from: five in a minute or 30 in an hour, and that address
waits; 300 an hour from all addresses together, and every sign-in waits. The password of now, asked for when you change it,
and a backup code are counted with them. Until a browser has signed in, a request may
carry at most 16 KB, and the page serves at most 256 connections at once. Behind a proxy every browser comes from the
proxy's address, so they share one count.

The sign-in is checked against the rules of [Latchwise](https://github.com/Ait0u5hi/latchwise) (a project of its own)
on every pull request (`crates/workroom/tests/sign_in_rules.rs`). What differs from its rules, and is known (the top of
`crates/signin/src/lib.rs` has the same list):

- Wrong guesses are limited for each address they come from, with a total for all addresses beside it. The rules count
  them for the whole app (SI-7).
- A password is taken as it was typed. The rules bring it to one Unicode form first (SI-5); an older Workroom would then
  refuse the same password.
- A signed-in person's request may carry 12 MB, because people attach files. The rules say 2 MB (SI-12).
- A change sent with `Sec-Fetch-Site: none` is taken, and so is one from the page's own address over plain HTTP when the
  page is served over HTTPS. The rules refuse both (SI-12).
- A wrong password, setup code or backup code is not written to the record. The rules want failures there too (SI-22).
- There is one backup code at a time. The rules speak of several (SI-19); using one means choosing a new password, which
  replaces the code anyway.
- Left out for now: roles (SI-21), and deleting an account or exporting a person's data from the
  page (SI-23). A person marked as removed is let in no more, and their sign-ins end.

**HTTPS, served by Workroom itself.** A page that listens beyond this machine is served over HTTPS on the same port
(`https.serve`: `auto`, the default, `on` or `off`). Browsers give the microphone and the clipboard only to a secure
page, and a password sent over plain HTTP can be read by anyone on the network. Plain HTTP still answers your own
browser on the machine at `127.0.0.1`; from anywhere else it is sent on to the HTTPS address.

The certificate is signed by a local authority Workroom makes the first time, kept in `https/` beside the settings file
(its key readable by you alone). It covers `localhost`, the machine's host name and `NAME.local`, and its addresses;
add the names your router or DNS gives it with `workroom config set https.names workroom.lan`. Each device trusts the
authority once: open `http://ADDRESS:7480/https` on it, download the authority's certificate, and follow the steps for
that device there (iPhone and iPad, Android, Windows, Mac, Linux and Firefox). Check that the SHA-256 the device shows
is the one `workroom start` printed. The certificate for the machine is signed again by itself when a name changes or
fewer than 30 days are left; the authority stays, so devices need not trust it again.

To use a certificate of your own instead, such as one your company's authority signed or one from Let's Encrypt, give
it as PEM files: `workroom config set https.cert /path/to/fullchain.pem` and `workroom config set https.key
/path/to/key.pem`. These settings apply from the next start and are set only from the terminal.

**Or behind what you already use**: a reverse proxy (Caddy, nginx, a load balancer) or a VPN such as Tailscale. A
page that listens on `127.0.0.1` alone serves plain HTTP unless `https.serve` is `on`, which is what a proxy on the same
machine wants. Behind a proxy:

- Point it at `http://127.0.0.1:7480` and pass the browser's `Host` header on. Every request through it needs a
  sign-in, even from you: the proxy cannot vouch for who is asking.
- Send `X-Forwarded-Proto: https` when the browser came over HTTPS, so the session cookie is marked `Secure`.
- Do not buffer `/api/events`, the page's live stream (nginx: `proxy_buffering off`).

Single sign-on, if you want it, goes in the proxy too (oauth2-proxy, Cloudflare Access and the like), in front of the
page password.

## Settings

`workroom config set KEY VALUE` writes `~/.config/workroom/config.toml`; `workroom config list` shows every setting and
where it comes from. An environment variable of the same meaning wins over the file, and a flag wins over both.

<!-- settings: made from SETTINGS in crates/settings/src/table.rs; WORKROOM_WRITE_README=1 cargo test -p settings readme_says writes it -->

| Setting | Variable | What it is | A project may set it |
|---|---|---|---|
| `home` | `WORKROOM_HOME` | The data folder (default $XDG_DATA_HOME/workroom, else ~/.local/share/workroom) | |
| `host` | `WORKROOM_HOST` | The address the page listens on (default 127.0.0.1); any other asks browsers for a page password | |
| `port` | `WORKROOM_PORT` | The port of the page (default 7480) | |
| `https.serve` | `WORKROOM_HTTPS` | Serve the page over HTTPS on its own port: auto (when it listens beyond this machine), on or off (default auto) | |
| `https.cert` | `WORKROOM_HTTPS_CERT` | A certificate of your own for HTTPS, a PEM file with its chain (with https.key); empty: one signed by Workroom's local authority | |
| `https.key` | `WORKROOM_HTTPS_KEY` | The private key of https.cert, a PEM file | |
| `https.names` | `WORKROOM_HTTPS_NAMES` | More names the local authority's certificate for this machine covers, split at commas, such as a name your router gives it (default: localhost, the host name and .local, its addresses) | |
| `restart.wait_minutes` | `WORKROOM_RESTART_WAIT_MINUTES` | How many minutes a restart of Workroom, such as for an update, waits at most for running checks and other commands that take long to end; it does not wait for turns: one that runs is cut and goes on by itself after the restart, and no new turn or long command starts meanwhile. A command that an earlier restart cut is waited for past this time, until it ends by itself, 45 minutes from its start at the most (default 10; 0: do not wait) | |
| `tasks.maker_quiet_hours` | `WORKROOM_MAKER_QUIET_HOURS` | How many hours a task that a script, a coordinator or another task drives waits for them to look at it before it is said to wait for you (default 4; 0: it stays with them) | |
| `agent.kind` | `WORKROOM_AGENT_KIND` | The agent program of the default login, which new work runs as unless agent.default names another: claude, antigravity, copilot or acp (default: the first of claude, copilot and antigravity found on PATH, one signed in first) | yes |
| `agent.kinds` | `WORKROOM_AGENT_KINDS` | More agent programs a person may choose for a task, in place of agent.kind: claude, antigravity, copilot, or the id of an account ([accounts.ID]), split at commas (default none) | |
| `agent.default` | `WORKROOM_AGENT_DEFAULT` | What new work runs as when nobody chooses (a task, a quick chat, an item a webhook, a schedule or another item makes): agent.kind's program, or one agent.kinds names, by its word or account id (default: agent.kind's) | |
| `agent.program` | `WORKROOM_AGENT_PROGRAM` | The agent program (default: the kind's program found on PATH: claude, agy or copilot) | yes |
| `agent.args` | `WORKROOM_AGENT_ARGS` | For an ACP agent, the words that start its ACP mode, split at spaces (default: the kind's, such as `acp`) | yes |
| `agent.login_file` | `WORKROOM_AGENT_LOGIN_FILE` | Its sign-in file, or `none` (default: the kind's, such as ~/.claude/.credentials.json, when it is there) | |
| `agent.egress` | `WORKROOM_AGENT_EGRESS` | The places an agent may reach, host:port,... (default: the kind's, api.anthropic.com:443 for claude; empty: none) | yes |
| `agent.commands_egress` | `WORKROOM_AGENT_COMMANDS_EGRESS` | The places the commands an agent runs, and tools that are programs, may reach too, host:port,... (default none: only the agent program itself connects anywhere). Whatever they can read can be sent there, to any account of that place. Claude Code's own commands still connect nowhere; an account on a model server of your own is not changed | yes |
| `agent.tools` | `WORKROOM_AGENT_TOOLS` | Folders with tools every agent may use, DIR:DIR..., shown read-only | yes |
| `agent.extra_ro` | `WORKROOM_AGENT_EXTRA_RO` | More read-only binds, SRC=DST,... | yes |
| `agent.fallback` | `WORKROOM_AGENT_FALLBACK` | Accounts in the order an item moves along when its account reaches its usage limit: an item on one of them goes on with the next that does not rest, in a new conversation in the same work; claude, antigravity, copilot or an account's id, split at commas. With none, or one alone, an item waits for the reset. While a model server of your own is off, an item on it goes on only with an account of the list on another server of your own (default none) | |
| `agent.turns_at_once` | `WORKROOM_AGENT_TURNS_AT_ONCE` | How many turns may run at once on an account or model server, each as ID=N, split at commas (qwen=1,claude=3); more wait in line, oldest first. Accounts on one model server of your own share its smallest number; turns that only read count, quick chats never wait (default none: no limit) | |
| `machine.turns` | `WORKROOM_MACHINE_TURNS` | How many turns may run at once on this machine; more wait in line, oldest first. Turns that only read, quick chats and coordinators do not count (default 0: no limit) | |
| `machine.free_memory` | `WORKROOM_MACHINE_FREE_MEMORY` | How many GB of this machine's memory must be free for a turn to start while another runs; while less is free, turns wait in line, and they start one after another. One alone always starts. Turns that only read, quick chats and coordinators do not wait for it (default 0: no limit) | |
| `machine.commands` | `WORKROOM_MACHINE_COMMANDS` | How many big commands may go at once on this machine: a project's check, its setup and the command that writes files again, a check an agent runs with run_check, and a workflow's command; more wait in line, oldest first. A setup that took little the last times is not counted: as many of those go beside them (default 0: no limit) | |
| `machine.command_memory` | `WORKROOM_MACHINE_COMMAND_MEMORY` | How many GB of this machine's memory must be free for a heavy command to start while another goes; one alone always starts (default: a quarter of the machine's memory, at most 8; 0: no limit) | |
| `machine.pause_below` | `WORKROOM_MACHINE_PAUSE_BELOW` | Below how many GB of free memory Workroom pauses commands that agents and it itself run, the newest first, until there is room again; none is ended, and the oldest always goes on (default: a twentieth of the machine's memory, at least 1 and at most 4; 0: never) | |
| `machine.free_disk` | `WORKROOM_MACHINE_FREE_DISK` | How many GB of the disk with Workroom's data are to stay free: while less is free, Workroom removes what its own test runs built for tasks, the task that has been still the longest first, until there is enough; the next run builds it again (default: a tenth of the disk, at least 5 and at most 50; 0: never) | |
| `machine.builds_days` | `WORKROOM_MACHINE_BUILDS_DAYS` | After how many days without anything in a task Workroom removes what its own test runs built for it, also with room on the disk; the next run builds it again (default 7; 0: never) | |
| `agent.quiet_minutes` | `WORKROOM_AGENT_QUIET_MINUTES` | How many minutes an agent's turn may go without a word from its program before Workroom ends it; time it waits for your answer does not count (default 30; 0: never) | |
| `agent.warm_minutes` | `WORKROOM_AGENT_WARM_MINUTES` | How many minutes an agent's program is kept ready after its turn, held still in its sandbox, so that the next message in the same task goes on in it instead of starting it again; it is ended sooner when the task's settings, account, model or base change, or the task is finished (default 0: off) | |
| `backup.keep` | `WORKROOM_BACKUP_KEEP` | How many daily backups of Workroom's own data (its database, the record, the settings folder; not keys, passwords or sign-ins) to keep in the backups folder of the data folder (default 7; 0: none are made) | |
| `base.check_remote` | `WORKROOM_BASE_CHECK_REMOTE` | Whether a task's first turn and Update from the base fetch the one remote branch the project's base branch follows (origin's main for main, say) and say in the task when the base is behind it, with a button that moves it forward (on, the default); update moves the base forward by itself first, only as a fast-forward (never when the base has commits of its own, or a change not committed would be overwritten); off fetches nothing; never for a plain folder Workroom keeps: on, update or off (default on) | |
| `rules.edits` | `WORKROOM_RULES_EDITS` | When an agent asks to change a file: allow, ask or deny (default ask) | yes |
| `rules.commands` | `WORKROOM_RULES_COMMANDS` | When an agent asks to run a command: allow, ask or deny (default ask) | yes |
| `rules.read_commands` | `WORKROOM_RULES_READ_COMMANDS` | A command that only lists, reads or searches files (ls, cat, grep and the like): allow, or ask as rules.commands says (default allow) | yes |
| `rules.other_tools` | `WORKROOM_RULES_OTHER_TOOLS` | When an agent asks to use another tool: allow, ask or deny (default ask) | yes |
| `rules.project_allow_days` | `WORKROOM_RULES_PROJECT_ALLOW_DAYS` | How many days an "always allow" given for a project holds; then it lapses, the record says so, and the agent's next such request asks again (default 0: until taken back) | |
| `intake.schedules` | `WORKROOM_INTAKE_SCHEDULES` | Whether the schedules written in workflow files make items by themselves: on or off (default off) | |
| `intake.hooks_start` | `WORKROOM_INTAKE_HOOKS_START` | An item a webhook made: wait (its first step's actions wait for you) or run (default wait) | |
| `sandbox.off` | `WORKROOM_SANDBOX_OFF` | Whether anything on this computer may run without a sandbox: never, attended (only work a person starts) or always (also what a schedule, a webhook or another agent starts); alone it changes nothing, agent.sandbox says which projects ask for it (default never) | |
| `agent.sandbox` | `WORKROOM_AGENT_SANDBOX` | Whether agents, and the checks and commands of their tasks, run in a sandbox: on, or off where sandbox.off allows it; an account with an API key keeps the sandbox (default on) | yes |
| `messages.reach` | `WORKROOM_MESSAGES_REACH` | Which other items' agents an agent may message: project (every item of its project), goal (those, and every item of its goal in the organization's other projects), family (the items its item made, made it, or were made beside it) or off (default project) | |
| `sessions.reach` | `WORKROOM_SESSIONS_REACH` | Which other items' sessions (conversations and records) an agent may read, read-only: project (every item of its project), goal (those, and every item of its goal in the organization's other projects), family (the items its item made, made it, or were made beside it) or off (default project) | |
| `web.search` | `WORKROOM_WEB_SEARCH` | Where a web search goes that an agent without a working one of its own asks Workroom for: exa or parallel (hosted, no key), searxng (your own server, at web.searxng) or off; each search asks as rules.other_tools says (default exa) | |
| `web.searxng` | `WORKROOM_WEB_SEARXNG` | The address of your own SearXNG server, such as http://127.0.0.1:8888, used when web.search is searxng; it may be on this machine or your network, and must have json among its search formats | |

<!-- end of settings -->

Each daily backup (`backup.keep`) is a data folder of its own: `workroom record verify --home` it checks it, and its
`README.txt` says how to go back to it. No key, password or sign-in is in it: not the accounts' and webhooks' keys, nor,
of the settings folder, the page's password and sign-ins, the `https` folder, the key `https.key` names, agents'
sign-in files, or another file that is a private key or a sign-in by its name (`.pem`, `.key`, `.env`) or by what it
holds. If they were lost too, choose the password again (`workroom password set`) and put your own certificate's key
back; Workroom makes its own https certificates again by itself, and each device that trusted the old one must trust
the new one.

A new version that has to change Workroom's database copies it first, into the `database-copies` folder of the data
folder (the newest two are kept), and the page says so meanwhile. To go back to such a copy, stop Workroom, then
`workroom database copies` lists them and `workroom database put-back NAME` says what would be lost; with `--yes` it does
it. The database until then is kept beside them, so that can be undone the same way. An older Workroom does not open a
database that a newer one changed: it says so on its page, and goes on by itself once a copy it can read is put back.

The `rules.*` settings are yours: Workroom ships no rules of its own beyond the defaults above, which ask you about
everything but a command that only reads files, as the agent's own reading tools do not ask either. That command is
judged by its shape (each program in it, joined by `|`, `;`, `&&` or `||`, with no redirection but to `/dev/null`, no
`$`, no backquote) and it still runs in the sandbox; a refusal of commands refuses it too. "Always allow" on a
command holds for the commands that start with the words you give (`cargo test`, also `cargo test 2>&1`); a line of
several commands joined the same way goes ahead when each of them is one you allowed by its words or only reads (`cd
crates/x && cargo test 2>&1 | tail` does, `cargo test; curl ...` asks). The words offered are ones that, allowed, let
that very line through under your rules: for a line of several commands that ask, the words of each (at most five),
given together with one press, each to change or leave out. A command that no words can cover is named, and the line
keeps asking because of it. Words that would let any code through
are never offered and not taken when you type them: a program that runs the code it is handed (`python3`, `bash`,
`node`) needs the script or module it runs after it (`python3 -m unittest`, `bash scripts/ci.sh`), never an option
such as `-c` or `-lc`, and one that only starts another (`sudo`, `env`, `nohup`, `timeout 10`, `time`, and the
runners `uv run`, `npm exec`, `pnpm dlx`, `poetry run`) is looked through to the one it starts (`timeout 10 cargo
test`, but not `sudo bash`). Such words that an earlier version took are taken out at the next start, each with an
entry in the record and a note in the task it was given in. A program allowed by its name alone (`make`, offered for
`make` with nothing after it) does not cover an option before what it runs (`make -f other.mk`, `git -c ...`), and one
that reads with some options and writes with others (`find`, `sort`, `sed`) covers only the uses that read. A rule that refuses a kind of request wins over "always
allow" given in a task. One given for a whole project holds until you take it back, or, with
`rules.project_allow_days`, for that many days: then it lapses (`project.rule_lapsed` in the record) and the next
such request asks you again. The days count from when you gave it, and one given before the setting keeps no end. One thing is not a rule
and does not change: a question an agent puts to you is yours to answer. An agent
cannot change your rules, since the settings file is outside its sandbox. A rule made stricter holds at once, from the
agent's next request, even in a turn that runs; a rule that lets agents do more is used from their next turn, and
"Before you start" asks you again first.

A project can have its own value of each setting the table marks, used for its agents in place of the one above,
whatever decided that. They go in the same file, under the project's folder:

```
[projects."/srv/work/game"]
agent.egress = "api.anthropic.com:443,apis.roblox.com:443"
agent.tools = "/opt/rokit/bin"
rules.commands = "allow"
```

`workroom config project DIR set KEY VALUE` writes them, `workroom config project DIR list` shows them beside what every
project has, and the project's row under Projects, in the page's Tasks view, does both. What a project does not set is as every
project has it. The agent program, its sign-in, the data folder and the port are the same for every project. "Before you
start" names each project that has settings of its own.

`config set` checks a value as `start` would and saves nothing it would refuse. A file with a key it does not know is
refused as a whole, so a typo never leaves a setting at its default without a word.

The **settings** button on the page shows the same list and changes the same file, with the same checks; each change
made there is written to the record. The data folder is changed in a terminal only. A running Workroom reads the
settings file again whenever it changes, from the page, `workroom config` or a text editor, so a saved setting needs no
restart: a rule is used at once (a stricter one from the agent's next request, a looser one from its next turn), and
every other setting from an agent's next turn, in a new sandbox. A change that lets agents do more than "Before you
start" said when you accepted it (a place on the network, a tool folder, a rule that asks less) shows that screen
again before the next agent starts; a change that only takes away does not. Only the data folder, the address and the
port are used from the next start: the Settings panel shows a change of them in one bar with a **Restart Workroom**
button, which starts the program again in place once no agent is at work. A settings file that cannot be used (a
typo) leaves agents with the settings from before, and the panel says why.

## Use it

1. **Add a project:** pick one of the git repositories Workroom finds in your home folder, browse to any folder, clone
   one from its address, or start a new folder. A folder git does not track yet is tracked from when you add it.
2. **Make a task and start the agent.** It gets a branch and a worktree of its own, and works on a copy in a sandbox.
3. **Answer it.** When the agent wants to use a tool or asks something, a card appears under its output. Your rules
   (below) can let a kind of request through or refuse it without asking you.
4. **Read the diff** in the Changes tab. You can send a follow-up. If you gave the project a check command (in its
   settings, under Check after each turn), such as `make test`, the task also shows whether it passed on that commit: the
   program runs it after each turn on the commit's files alone, in a sandbox with no network (or, when its settings say
   so, only when you ask with Run the check, or once, when you finish the task, with a
   [quick check](docs/quick-check.md) after each turn). Workroom has no review of its own: a second agent that
   reviews the work is a step of a workflow you write
   ([an example](docs/examples/workflows/build-and-review.yaml)).
5. **Merge it or discard it.** The merge is a local `git merge` into the branch that is checked out in your project
   folder. If newer work there changed the same files, Finish says so and offers to have the agent combine the two
   in the task; then you finish. A document or picture the agent does not combine is yours to choose: one version, the
   other, or both side by side. After the merge the task's worktree is removed and its branch deleted, since the
   base branch holds the work (a worktree with anything in it that is not committed stays; build output such as
   `__pycache__` does not count); a message to the task makes them again. A discarded task's branch stays.
   For a project whose remote takes work by pull request, Push branch and Open draft PR hand the branch on there
   instead: each shows its exact command (`git push`, `gh pr create --draft`) before it runs with your own sign-in,
   and the record keeps what ran. The work goes out as one commit in your name, so what the agent wrote and took out
   again on the way stays on your computer. If all finished work of a project on GitHub is to go in that way, set it in
   the project's settings, under How finished work goes in: Finish then opens the pull request, and the task is finished
   once somebody has merged it. A task's details show its work copy's folder, to open in an editor or a terminal.
   When the project is Workroom's own source and the running program was built in it, the finish says the running
   program is unchanged: build it again your way, then Restart Workroom in Settings.

You can run several tasks at once. If the program is stopped or killed, its agents end with it. At the next start, what
they had written is brought back, and a follow-up resumes the conversation.

The same works from a terminal or a script: `workroom task start "Fix the login page"` in the project's folder, then
`workroom task wait N` and `workroom task finish N`, with `--json` for programs
([docs/task-command.md](docs/task-command.md)).

An agent has the programs in `/usr/bin` and nothing from your home folder. To give it more, such as a Node.js or Rust
installation, name the tool's own folder: `workroom config set agent.tools /path/to/node`, with a colon between two
folders. Agents can read everything in such a folder. Their commands and the project's check have no network, so a
build needs its packages there too: `workroom doctor`, and adding a project, name the toolchains and package caches
this machine has that agents are not shown (rustup's toolchain, cargo's packages, Node.js, npm's cache, Playwright's
browsers), with the exact `workroom config set` line that shows them read-only.

## What to know first

- The agent's only way to the network is `api.anthropic.com:443`. Its commands have no network at all, so a project's
  packages must already be in the repository, or in a package cache shown read-only (`workroom doctor` names the ones
  this machine has). Files a build makes that the project commits (a built page, generated code) are made by the
  agent in its sandbox like any other change, so the build's tools must be shown there too; a check that builds them
  and compares (`git diff --exit-code` does not work there: the check's copy has no git) is where a stale one shows.
- The agent's own sign-in file is inside its sandbox, read-only, because the `claude` program needs it. Settings are
  switched on to keep it from the agent's tools, and **they are not proven**: nothing has tried to get past them.
- Any program that runs as you on this machine can use the page without the password. The password guards the other
  ways in.
- A project's `CLAUDE.md` and `AGENTS.md` are passed to the agent (both when both are there, `CLAUDE.md` first). Its
  `.claude/settings` files are not used.
- Nothing is pushed for you, and the commits are not signed.

`workroom record verify` checks the record of every step and names each line that was changed, removed or
added by hand. [docs/record.md](docs/record.md) lists every action an entry can name.

`GET /api/health` says whether Workroom can go on with its work: the database answers, the record checks out, there is
room to write, the clock thread is looking, "Before you start" is accepted, and a backup was made in the last two days. Its `status` is `pass`, `warn` or
`fail`, with each check beside it, in the shape of the IETF health-check draft; a `fail` comes with HTTP 503. Each check
is the same item that `workroom doctor --json` and `GET /api/record/verify` give: its `name`, `status`, `words` and, when
there is something to do, `fix`. Like the
rest of `/api/`, it answers only you on this machine, or a browser signed in with the password, so a monitor runs here
as you: `curl -fsS http://127.0.0.1:7480/api/health`.

## Read more

- [docs/architecture.md](docs/architecture.md): how the parts fit, and what they do and do not protect against
- [docs/first-run.md](docs/first-run.md): what happens the first time you run it, and its commands
- [docs/agents.md](docs/agents.md): the agent programs, accounts, local models, organizations, named agents and tools
- [docs/workflows.md](docs/workflows.md): writing a workflow, how one runs, and schedules
- [docs/intake.md](docs/intake.md): webhooks, work that starts from outside
- [docs/task-command.md](docs/task-command.md): `workroom task`, tasks from a terminal or a script
- [docs/quick-check.md](docs/quick-check.md): a command of yours the agent can run on what its task changed, while it works
- [docs/ready-build.md](docs/ready-build.md): a build kept ready, so that a new task's first test run need not build everything
- [docs/messages.md](docs/messages.md): messages between agents
- [docs/team-chats.md](docs/team-chats.md): you and several agents in one conversation
- [docs/keyboard.md](docs/keyboard.md): the page's keys, and why they are the ones they are
- [docs/notices.md](docs/notices.md): the notifications behind the bell, and What's new
- [docs/budgets.md](docs/budgets.md): what agents use, and the limits you set on it
- [docs/record.md](docs/record.md): every action the record can hold, and what the page says for each
- [docs/roadmap.md](docs/roadmap.md): what is here, what is next, and what the first version leaves out
- [CONTRIBUTING.md](CONTRIBUTING.md): how to set up a clone and propose a change
- [docs/publishing.md](docs/publishing.md): how a change becomes public, and how a release is made
- [AGENTS.md](AGENTS.md): instructions for coding agents that work on this repository
- [SECURITY.md](SECURITY.md): how to report a vulnerability

Licensed under [Apache-2.0](LICENSE).
