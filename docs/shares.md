# Shared folders

An agent works in a sandbox that shows it its task's copy of the project and nothing else of yours. When it needs
to read something more (another project's code, a repository, a folder of notes or data), it asks, and you decide on a
card. Nobody types a command or edits a setting.

## How an agent asks

Every agent has Workroom's own server ([messages.md](messages.md)), with messages between agents on or off, and on it
the tool `ask_for_folder`.

| Tool | What it does |
|---|---|
| `ask_for_folder` | `what` (one line: what it needs to read, such as "the fleet-tools repository"), `why`, and optionally `path` (where it thinks the folder is) and `for` (`task`, the default, or `project`, when it thinks every task of the project will need it) |

Nothing is shown to the agent then, and the call does not wait. The agent is told that it asked, and to end its turn
saying what it will do once it can read the folder. Its answer is the same whatever it named, so it learns nothing of
your folders or projects from asking. One turn asks at most 3 times; at most 5 asks of one item wait at once.

## The card

The ask waits for you in Needs you and in the task's conversation, with what the agent needs and why. The card offers
a folder: the path the agent gave when it is a folder, else one of your projects whose name the ask names. Change it
by typing a path (`~` is your home folder), picking one of your projects, or Browse. Then:

- **Allow for this task**: only this task's agent sees the folder.
- **Allow for the whole project**: every task of the project sees it, now and later.
- In a team chat, **Allow for the whole team** and **Only for this agent** ([team-chats.md](team-chats.md)).
- **Not now**: nothing is shared. The agent is not told by itself; say why in a message if you like.

Allowed, the folder is shown read-only at `/opt/ref/NAME` (NAME from the folder's own name, made unique in the
project, or in the quick chat) from the agent's next turn. Workroom then sends the task a message, as yours, that says where it is: at once
when the agent is idle, after its turn when it is working, never to a task that has ended. Over the API:
`POST /api/shares/ID/allow` with `{"folder": "/path", "for": "task"}` (`"tell": false` sends no message) and
`POST /api/shares/ID/decline`.

## Sharing without being asked

A task's Details and a project's settings list the folders shared there, each with **Stop sharing**, and have
**Share a folder…**. Over the API: `POST /api/shares` with `{"task_id": N, "folder": "/path"}` or
`{"project_id": N, "folder": "/path"}`, `POST /api/shares/ID/remove`, and `GET /api/tasks/N/shares` and
`GET /api/projects/N/shares`. A share taken back is gone from each task's next turn.

## What is never shared

A share is a read-only bind, and the rules for `agent.extra_ro` binds hold for it ([architecture.md](architecture.md)):
no folder that holds or lies in a sign-in (any account's, any agent program's default), a folder of the home folder
that can hold keys (`~/.ssh`, `~/.aws`, `~/.config/gh` and the rest), or Workroom's data folder, and so not your home
folder itself. A folder is kept by its real path (links followed when you share it), and checked again before every
turn: one that is gone, moved, or swapped for a link elsewhere is left out of the sandbox, not followed. Everything
else in a shared folder is shown, `.git` included: share a repository whose remote address holds a token, and the agent
can read the token. The agent can never write to it.

A share is your answer, like an "always allow" in a project: it is not in the settings file, does not change "Before
you start", and needs no restart. The agent is told its shares when its conversation begins (Claude Code at each turn, and
an agent of a team chat too, whatever program it runs, but not with a command of the agent's own such as `/compact`), and by the message Workroom sends when you allow one.

## In the record

`share.ask` by the agent (what, why, the path it gave, task or project), and by you: `share.allow` and `share.add`
(the folder, where it is shown, task or project), `share.decline` and `share.remove`.
