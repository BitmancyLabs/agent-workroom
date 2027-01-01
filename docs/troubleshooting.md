# When something does not work

Find the message you have, or the one most like it. Each part says why it comes and what to do. A `…` stands for what
differs from one computer to the next, such as a folder.

Two commands help with most of this. `workroom doctor` checks this computer and prints how to mend what it finds; it
changes nothing. `workroom start` prints what stops it. Workroom never runs `sudo` itself: where a fix needs it, you run
the line.

## The install refuses the folder

```text
install: others can write in …, so they could replace the programs. Close it to them, then run this again: chmod go-w "…". Or install somewhere else of your own with --dir
install: … belongs to someone else; install somewhere of your own with --dir
install: … is a link; give the folder it leads to with --dir
```

**Why:** the programs run as you, so the folder they are in must be yours, and nobody else may be able to change what is
in it. A group of your own, with nobody else in it, is fine; where the script cannot make sure of that, it refuses.

**What to do:** for the first message, run the `chmod` line it prints, then the install again. For the others, give
another folder: `sh -s -- --dir "$HOME/bin"` in place of `sh` at the end of the install line. If a folder in your own
home belongs to someone else, `ls -ld` shows to whom; often it was made with `sudo`.

## The install says that Rust or a C compiler is missing

```text
install: building from source needs what is not here:
install:   Rust, through rustup (https://rustup.rs), for this user:
install:   a C compiler: sudo apt-get install build-essential
install: install those, then run this again
```

**Why:** there is no release yet, so the script builds Workroom from its source, and that needs both.

**What to do:** run the lines printed under each, then the install again. If you have just installed Rust and it is
still said to be missing, run `. "$HOME/.cargo/env"` or open a new terminal.

## The build ends before it says "Installed"

The last line of Workroom's own is this one, and no line that begins with `Installed:` comes after it:

```text
Building (the first build takes a few minutes)
```

**Why:** the lines above the end are from cargo, which builds the program, and say what stopped it. Two causes are
common:

- **Memory.** Words such as `signal: 9` or `SIGKILL` mean that something ended the compiler, which is nearly always the
  system when memory runs out. The build needs at least 4 GB. `free -h` shows what there is.
- **Disk.** `No space left on device` means what it says. The build needs about 2.5 GB, and the page's tools up to
  600 MB more. `df -h ~` shows what is free.

**What to do:** for memory, close other programs and build with fewer parts at once: run `export CARGO_BUILD_JOBS=1`,
then the install again in the same terminal. It takes longer. For disk, make room and run the install again. It goes on
from what is built already.

When the page could not be built, that is said instead:

```text
install: the page could not be built, so nothing was installed
```

The line above it that begins with `build_page:` says why. Often it is the download of Node.js or of the page's
packages:

```text
build_page: Node.js could not be downloaded. …
build_page: the page's packages could not be fetched
```

See whether this computer reaches `nodejs.org` and `registry.npmjs.org`, then run the install again.

## `workroom` is not found

Your shell says `workroom: command not found`, or something like it, after the install went well. The install said, and
`workroom doctor` says when you start it by its whole path:

```text
… is not on your PATH. Add it, for this shell and the next ones:
warn  install        … is not on PATH, so `workroom` alone is not found
```

**Why:** the shell looks for programs only in the folders of its `PATH`, and `~/.local/bin` is not one of them there.

**What to do:** run the two lines the install printed. For the usual folder, the first is
`export PATH="$HOME/.local/bin:$PATH"`. It holds for this terminal; the second puts the same line in `~/.profile`, which
is read when you log in next. If it is still not found, look whether the program is there:
`ls -l ~/.local/bin/workroom`.

## A sandboxed program could not start

`workroom start` ends, and both it and `workroom doctor` show a line that begins like this:

```text
workroom start: this machine is not ready for agents:
FAIL  sandbox        a sandboxed program could not start: …
```

**Why:** agents work in a sandbox, and this computer does not let it start. On Ubuntu 24.04 and newer it is nearly
always the system's own restriction. Then this stands under it:

```text
Ubuntu's AppArmor restriction on user namespaces is on, and bubblewrap needs one.
The narrow fix lets only /usr/bin/bwrap make them, and lasts across reboots:
```

**What to do:** copy the lines printed under "The narrow fix", from `sudo tee` to `sudo systemctl reload apparmor`, into
the terminal, then run `workroom doctor` again.

Where those words are not there, the cause can't be known from the message alone. Look at what comes after "could not
start:", and whether you are in a container: many forbid a sandbox inside them, and then Workroom has to run outside it.
Agents can also work [without a sandbox](agents.md#without-a-sandbox); read there first what you give up.

Other lines of the same list name a program that is missing, with the command that installs it under them:

```text
FAIL  bubblewrap     bubblewrap is not installed (… is missing)
FAIL  socat          socat is not installed (… is missing): an agent's one way to the network needs it
```

This one is about Claude Code alone. Other agents work, and the lines under it say what to do:

```text
Claude Code can't run commands on this computer. …
```

## The port is taken

```text
workroom start: cannot listen on …: … (is another Workroom running? try --port)
warn  port           127.0.0.1:… is taken (…); a Workroom may be running there already
```

**Why:** another program listens at the page's address already. Most often it is Workroom itself, in another terminal or
as a service.

**What to do:** open <http://127.0.0.1:7480/>. If the page is there, Workroom runs and you need not start it again;
`workroom service status` says whether it is the service. If it is another program, `ss -ltnp` shows which one has the
port. Then take another port: `workroom start --port 7481`, or `workroom config set port 7481` for every start.

If the message does not say that the address is in use, look at the address instead: the one given with `--host`, or in
the setting `host`, has to be one of this computer's own.

## The page does not open from another computer

**The browser says that it can't connect.** As long as you set nothing else, the page listens on `127.0.0.1`, which only
the computer itself reaches. Open it there, or follow [remote.md](remote.md): through SSH, or with
`workroom start --host 0.0.0.0` and a page password. If you did that already, look at the firewall of the computer
Workroom runs on, and whether both are on the same network.

**The browser warns of the certificate.** From elsewhere the page comes over HTTPS, signed by an authority of Workroom's
own that your device does not know yet. Each device trusts it once: open `http://ADDRESS:7480/https` on it
([how](remote.md)).

**The page is one line of text:**

```text
Workroom answers only requests addressed to 127.0.0.1
this Workroom has no page password, so it answers only its own user on its own machine: run `workroom password set` there, or start it again for a new setup link
```

The first comes when the address in the browser is not `127.0.0.1` or `localhost` with the page's own port. Through SSH,
use the same port on both sides. For the second, do what it says, on the computer Workroom runs on.

## The service cannot be installed

```text
workroom service install: there is no systemd user session here (XDG_RUNTIME_DIR is not set, or there is no systemctl)
A service needs systemd's user manager, which a container or WSL often does not have.
```

**Why:** the service is run by the part of systemd that each user has. It is missing in most containers and in WSL
without systemd. It can also be missing in a terminal where you became this user with `su` or `sudo`.

**What to do:** if you changed users, log in as this user directly, on the desktop or over SSH, and try again. Otherwise
run `workroom start` in a terminal, or in `tmux` or `screen` to keep it after you leave.

If the service was installed but the page does not answer, `workroom service logs` shows what it printed.

## No agent program is found

`workroom doctor` says the first, a task the second. On the Accounts page the program is shown with the third:

```text
warn  agent program  no agent program is on this machine yet (Workroom looks for Claude Code, GitHub Copilot CLI and Antigravity CLI)
No agent program is on this machine yet, so this task has nothing to run as.
Not installed
```

**Why:** the program is not installed, or it is in a folder that is not on the `PATH` Workroom was started with. A
service keeps the `PATH` of the terminal it was installed from.

**What to do:** see whether your own terminal finds it: `command -v claude` (or `copilot`, or `agy`).

- It prints nothing: install the program. `workroom doctor` prints how.
- It prints a path: start Workroom again from that terminal; for a service, run `workroom service install` again there.

Or use none: add a model server of your own or an API key on the Accounts page.

## The agent is not signed in

`workroom doctor` says the first. The others are shown in a task, and the last on the Accounts page:

```text
warn  sign-in        no sign-in file for the agent program was found
… is not signed in, so this task stopped.
the agent is not signed in: …
The agent could not sign in, twice. Run `claude` yourself once in a terminal to renew the sign-in, then send a follow-up.
Not signed in
```

**Why:** nobody signed in with that program as this user, the sign-in has ended, or the program could not renew it from
inside the sandbox. Which one it is, the message does not always say.

**What to do:** sign in from the Accounts page, or in a terminal with the program's own command: `claude auth login`,
`copilot login`, or `agy` once. Then send the task a message, and it goes on.

If the program itself says that you are signed in, it may keep the sign-in in the system's keyring, which a sandbox
cannot reach. For Copilot CLI the Accounts page then shows "Signed in" all the same, and these words with it:

```text
token in the system keyring
```

[What each program needs](agents.md#what-each-needs) names the file it has to be in. The first message is no problem
when new work runs on a model server of your own or with an API key.

## The plan's limit is reached

A task shows one of the first two, the Accounts page the last:

```text
… has reached its usage limit, so this task stopped.
The account … reached its usage limit…. It rests until …, and Workroom starts this turn again by itself then.
Resting until …
```

**Why:** the company whose plan you use lets you do only so much in a stretch of time. Workroom does not set that limit
and cannot lift it.

**What to do:** if the message says that the task goes on, or that Workroom starts the turn again, by itself, you can
wait: it does so at the time named, as long as Workroom runs then. A time alone does not mean that. A turn that the
limit cuts again after such a start is not started a third time, and the message says so. In every other case, send the
task a message once the limit is over, and it goes on. To go on sooner, pick another agent or account in the task and
press **Switch and go on**. To have that happen by itself next time, list your accounts in `agent.fallback`
([accounts](agents.md#accounts)).

A limit you set yourself is a budget: see [budgets.md](budgets.md).

## Report it

If nothing here helps, [open an issue](https://github.com/BitmancyLabs/agent-workroom/issues/new/choose). There is a
form for "It does not install or start" and one for "Something is wrong". They ask for:

- what you did, and the last lines that were printed
- what `workroom --version` and `workroom doctor` print, if it got that far
- your system, such as Ubuntu 24.04 on x86-64, and the agent program, if it was about one

**Leave out**, since everybody can read an issue:

- passwords, API keys, sign-in files, and the one-time setup link `workroom start` prints
- your name, and folder names that hold it: `workroom doctor` prints paths in your home folder
- names and addresses of your computers and model servers, and the names of your projects and accounts
- what your files and conversations say; look at a picture of the page for it before you add one

Report a security problem [privately](https://github.com/BitmancyLabs/agent-workroom/security/advisories/new), never in
an issue.
