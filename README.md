<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/banner-dark.webp">
    <img src="docs/assets/banner-light.webp" width="760" alt="Workroom: your AI subscriptions and models, working as one team.">
  </picture>
</p>

<p align="center">
  <a href="#quick-start"><strong>Quick start</strong></a> ·
  <a href="#features"><strong>Features</strong></a> ·
  <a href="#works-with"><strong>Works with</strong></a> ·
  <a href="docs/README.md"><strong>Docs</strong></a> ·
  <a href="#faq"><strong>FAQ</strong></a>
</p>

<p align="center">
  <a href="https://github.com/BitmancyLabs/agent-workroom/actions/workflows/ci.yml"><img src="https://github.com/BitmancyLabs/agent-workroom/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI status"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue" alt="Apache 2.0 license"></a>
  <img src="https://img.shields.io/badge/runs%20on-Linux-blue" alt="Runs on Linux">
  <img src="https://img.shields.io/badge/status-early-orange" alt="Early: no release yet">
</p>

<br/>

**You pay for several AI plans and run a model or two of your own. Each one sits in its own window, waiting for you.**

Workroom puts them on one page. You give your agents names and jobs, choose the login and model each one uses, and draw
the steps their work goes through. They do the work in sandboxes on your own computer, and you see in one place what
needs you.

| | Step | What happens |
| --- | --- | --- |
| **01** | **Connect what you have** | Claude Code, Copilot CLI, Antigravity CLI, API keys, and the model servers running on your computer. You can add several Claude Code or Copilot logins. |
| **02** | **Set up your team** | An organization with named agents, each with its own job, login and model, and workflows you build yourself. |
| **03** | **Hand out work** | Each task gets a copy of the project and a sandbox. You answer questions, read what changed, and keep it or throw it away. |

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/overview-dark.webp">
    <img src="docs/assets/overview-light.webp" width="900" alt="The Overview of a plant shop's Workroom: nine tasks in two projects, two running, and five that need an answer, the first a request to run the shop's tests.">
  </picture>
  <br/><sub>The Overview, on a made-up plant shop.</sub>
</p>

## Workroom is for you if

- ✅ You have **more than one AI login**, plan or local model, and want them to share the work
- ✅ You want agents with **names and jobs**, not one long chat
- ✅ You want to decide **the steps yourself**: who drafts, who checks, and where it waits for your OK
- ✅ You want agents to **ask before they act**, and to work where they can't reach the rest of your files
- ✅ Your work is code, or **letters, research and spreadsheets**
- ✅ You want it on **your own computer**, with no account to make

## Features

<table>
<tr>
<td width="33%" valign="top">
<h3>🔑 All your logins in one place</h3>
Several plans of the same program, API keys and model servers of your own, each with how much of it is used. When
one reaches its limit, work can go on with the next one you listed.
<a href="docs/agents.md#accounts">Accounts</a>
</td>
<td width="33%" valign="top">
<h3>🏠 Your own models</h3>
Finds Ollama, LM Studio, llama.cpp, vLLM and SGLang on your computer and fills in the address, the model and the
context size.
<a href="docs/agents.md#local-models">Local models</a>
</td>
<td width="33%" valign="top">
<h3>🏢 Organizations and agents</h3>
Name your agents, say what each is for and which login and model it uses. Each organization keeps its own agents,
projects, goals and workflows.
<a href="docs/agents.md#organizations">Organizations</a> · <a href="docs/goals.md">Goals</a>
</td>
</tr>
<tr>
<td valign="top">
<h3>🧭 Workflows you build</h3>
Draw the steps as boxes and arrows, or write them in a file. Start from a template or from nothing: Workroom adds no
step, and no review, of its own.
<a href="docs/workflows.md">Workflows</a>
</td>
<td valign="top">
<h3>💬 Agents that talk</h3>
Agents message each other about their tasks, you can put two to six in one team chat, and a project can have a
coordinator that hands out the work.
<a href="docs/messages.md">Messages</a> · <a href="docs/team-chats.md">Team chats</a> · <a href="docs/coordinator.md">Coordinator</a>
</td>
<td valign="top">
<h3>🙋 It asks you first</h3>
Changing files, running commands and using other tools come to you as a card, on your computer or phone, until your
rules say otherwise.
<a href="docs/settings.md#your-rules">Rules</a>
</td>
</tr>
<tr>
<td valign="top">
<h3>🛡️ A sandbox for each task</h3>
An agent works on a copy of your project. It sees your other files only where you allow it, and its commands reach
no network until you open a place. Your own files change when you finish the task.
<a href="docs/architecture.md">How it fits together</a>
</td>
<td valign="top">
<h3>💵 Budgets</h3>
Set a limit in dollars, tokens or turns for an account, an organization or a workflow. It is checked before each
turn starts.
<a href="docs/budgets.md">Budgets</a>
</td>
<td valign="top">
<h3>🧾 A record you can check</h3>
Every step, question and answer is written down, and one command shows whether anyone changed it afterwards.
<a href="docs/record.md">Record</a>
</td>
</tr>
<tr>
<td valign="top">
<h3>🧠 Memory</h3>
Each project keeps notes for its next tasks: what was decided, what went wrong, how you like things done. You can
read and change them all.
<a href="docs/memory.md">Memory</a>
</td>
<td valign="top">
<h3>⏰ Schedules and webhooks</h3>
Work that starts by itself, every morning or when another program calls. Schedules are off until you turn them on,
and what comes in from outside waits for you.
<a href="docs/workflows.md#schedules">Schedules</a> · <a href="docs/intake.md">Webhooks</a>
</td>
<td valign="top">
<h3>📄 Not only code</h3>
A project can be any folder, with documents and spreadsheets in it. Workroom keeps its history for you and never
talks about git there.
<a href="docs/files.md">Files</a>
</td>
</tr>
</table>

<table>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/assets/task-dark.webp">
        <img src="docs/assets/task-light.webp" alt="A task: the Builder has changed two files, says what a gift card does to an order's total, and asks to run the shop's tests, with Allow, Always allow and Deny.">
      </picture>
      <p align="center"><strong>A task</strong><br/>What the agent did, in its own words, and its question with the answer one press away.</p>
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/assets/workflow-dark.webp">
        <img src="docs/assets/workflow-light.webp" alt="A workflow as a graph: To do, Drafting, Waiting for my OK, Approved, with ways back for changes and when the writer is stuck.">
      </picture>
      <p align="center"><strong>Your workflow</strong><br/>Steps are boxes and outcomes are arrows. This one drafts, then waits for your OK.</p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/assets/board-dark.webp">
        <img src="docs/assets/board-light.webp" alt="The board of the shop's site: tasks in the columns Proposed, Doing the work, and Plan ready.">
      </picture>
      <p align="center"><strong>The board</strong><br/>Every task in the step it is at. Drag a card to move it.</p>
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/assets/accounts-dark.webp">
        <img src="docs/assets/accounts-light.webp" alt="The Accounts page: two Claude Code logins with how much of each plan is used, and a Qwen model on this computer.">
      </picture>
      <p align="center"><strong>Your accounts</strong><br/>Each login and model server, how much of it is used, and which agents run on it.</p>
    </td>
  </tr>
</table>

## Quick start

You need Linux (x86-64 or ARM64). Do this as yourself, not as root.

**1. Install.** There is no release yet, so the script builds Workroom from its source. That takes about 5 to 15 minutes,
about 2.5 GB of disk, and at least 4 GB of memory while it builds.

```sh
sudo apt-get update
sudo apt-get install bubblewrap socat git curl build-essential
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain none
. "$HOME/.cargo/env"
curl -fsSL https://raw.githubusercontent.com/BitmancyLabs/agent-workroom/main/scripts/install.sh | sh
```

On Fedora, `sudo dnf install bubblewrap socat git curl gcc` takes the place of the first two lines. If you have Rust
through rustup already, leave out the two lines after them.

**2. Start it,** and open <http://127.0.0.1:7480/> in a browser on the same computer.

```sh
export PATH="$HOME/.local/bin:$PATH"
workroom start
```

The first line lets this terminal find `workroom`. When the script ended with a line about your PATH, run the lines it
printed instead: they do the same for the next terminals too.

The page leads you through the rest: the check of your computer, your accounts, your rules, the first project and the
first task. `workroom setup` does the checks, the settings and "Before you start" in a terminal instead. While a check of
the computer fails, `workroom start` does not open the page: it prints how to mend it and ends. Run what it prints, then
`workroom start` again. On Ubuntu 24.04 and newer that can be a command that lets the sandbox start.

An agent program that is signed in on your computer is used as it is. With none, add a model server of your own or an
API key on the page.

To keep it running in the background, use `workroom service install`
([more](docs/install.md#run-it-as-a-service)). Other ways to install, updating and removing are in
[docs/install.md](docs/install.md). If something does not work, see [docs/troubleshooting.md](docs/troubleshooting.md).

## Works with

| Program | Runs on | How far it is tried |
| --- | --- | --- |
| Claude Code | Your Claude plans, an API key, or a model server of your own | The one used most |
| Antigravity CLI | Its own login | Short turns with the real program |
| GitHub Copilot CLI | Your Copilot logins | Starts and reaches GitHub; a full turn with a real model is still to be tried |
| Hermes Agent, Pi | A model server of your own | Real turns on Qwen models served locally |
| Any program that speaks the [Agent Client Protocol](https://agentclientprotocol.com) | Whatever it runs on | Tested with a stand-in program |
| No program ("Model only") | A model server of your own, or a key for OpenAI, Gemini or another provider | The plain model with a few tools; not yet tried with a paid key |

[docs/agents.md](docs/agents.md) says what each can do, what it reaches on the network, and what was checked.

## What Workroom is not

- **Not a new agent.** It runs the agent programs you already use, unchanged, with your own logins.
- **Not a method.** No built-in review, no fixed way of working. The templates are examples you copy and change.
- **Not a cloud service.** There is no hosted version. It runs on your computer.
- **Not finished.** See [Status](#status).

## FAQ

<details>
<summary><strong>Does it send my work anywhere?</strong></summary>

Workroom itself sends nothing: it has no account and no telemetry. What an agent reads and writes goes to the company
whose model it uses, as it does without Workroom. With a model on your own computer it stays there. A web search or a web
page an agent asks Workroom for leaves your computer too, and comes to you first unless your rules say otherwise.
</details>

<details>
<summary><strong>Does it read my passwords or sign-ins?</strong></summary>

You sign in with each program's own command, or from the Accounts page, which runs that command for you. Workroom starts
the unchanged program and never copies or passes on its sign-in. The sign-in file is inside the agent's sandbox,
read-only, because the program needs it. The agent's own tools are kept away from it, but nobody has yet tested that by
trying to get past it: see [what to know first](docs/using.md#what-to-know-first).
</details>

<details>
<summary><strong>Do I need Claude Code?</strong></summary>

No. Any program in the table above will do, or a model server of your own with no agent program at all. Claude Code is the
one tried most.
</details>

<details>
<summary><strong>Do I need to know git, or how to code?</strong></summary>

No. Pick a folder and say what you want done. Workroom keeps the folder's earlier versions itself, and shows what changed
before anything goes back into your folder. Installing it does take a terminal today.
</details>

<details>
<summary><strong>Can I use it from my phone?</strong></summary>

Yes. The page is the same on a phone. Reach it over your own network with a page password and HTTPS, or through SSH:
see [open it from another computer or phone](docs/remote.md).
</details>

<details>
<summary><strong>Can a team share one Workroom?</strong></summary>

Not yet. One Workroom belongs to one person. Organizations keep your own kinds of work apart; they are not sign-ins for
other people.
</details>

<details>
<summary><strong>Is it free?</strong></summary>

Yes. Workroom is open source under the Apache License 2.0. The agents use your own plans, keys or models, and those cost
what they cost.
</details>

## Status

Early: version 0.0.1, and no release yet. It runs on Linux only; macOS and Windows are not supported, and Windows' WSL 2
has not been tried. The name may still change. What is here and what comes next is in
[docs/roadmap.md](docs/roadmap.md), and what changed is in [CHANGELOG.md](CHANGELOG.md).

## Documentation

Every guide is listed in [docs/README.md](docs/README.md). Good places to start:
[using Workroom](docs/using.md), [agents and accounts](docs/agents.md), [workflows](docs/workflows.md) and
[every setting](docs/settings.md).

## Contributing

[CONTRIBUTING.md](CONTRIBUTING.md) says how to set up a clone and propose a change, [AGENTS.md](AGENTS.md) is for coding
agents that work on this repository, and [SECURITY.md](SECURITY.md) says how to report a security problem.

## License

Apache License 2.0: see [LICENSE](LICENSE) and [NOTICE](NOTICE).
