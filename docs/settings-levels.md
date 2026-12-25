# Where each setting comes from

Workroom has one order for every setting, and the page shows it. Each value passes through these levels, from the
farthest to the nearest. The nearest level that sets a value wins.

| Level | What it is | Where you change it |
|---|---|---|
| Workroom's default | What Workroom does when nobody chose: ask before a change or a command, reach no network | Nowhere: it is the program's own |
| This computer | The settings file, for every project on this computer | Settings, or `workroom config set KEY VALUE` |
| Organization | Limits for every project in it. A limit only makes things stricter | Organizations, Edit, "Limits for every project in it"; or its `org.md` |
| Workspace | Limits for every project in it, only where the project is in one. They only make things stricter too | Organizations, Edit at the workspace, "Limits for every project in it"; or its `workspace.md` |
| Project | The project's own values | The project's settings, or `workroom config project DIR set KEY VALUE` |

A task then runs with what its project has. Its own choices (which agent, which model, plans first or not) are on
the task's page and in New task, and win for that task only.

```
Workroom's default  >  This computer  >  Organization  >  Workspace, if any  >  Project  >  Task
 (nobody chose)        (Settings)        (limits only)    (limits only)         (its own)   (its agent, model, mode)
```

## Worked examples

- **Nothing is set anywhere.** Agents ask before running a command: that is Workroom's default.
- **This computer says "Allow", a project says "Ask".** That project's agents ask; every other project's agents go
  ahead. To give the project the computer's value back, press "Use every project's" (Reset) under its setting.
- **A project says "Allow", its organization's limit is "Ask".** Its agents ask. In the project's settings "Allow"
  is locked, with the organization named, and its old value is crossed out in that setting's levels (open its row under Where these settings come from) until the
  limit goes.
- **An organization sets no limit, one of its workspaces says "Ask".** The agents of that workspace's projects ask before
  each command, and those of the organization's other projects go on as they were. The levels name the workspace.
- **A project lists its own places agents may reach.** That list takes the place of this computer's list; it does not
  add to it. Put the computer's places in the project's list too if the project still needs them. This holds for
  every list a project can set: places agents may reach, tool folders and more read-only folders.
- **Words for agents add up; lists do not.** An organization's notes, its workspace's, a goal, a project's instructions and a named
  agent's instructions are all told to the agent, in that order: each adds to the ones before. A list setting is the
  other way round: the nearest list is the whole list. Each list says which it does where it is set.
- **A value comes from an environment variable** (`WORKROOM_AGENT_KIND`, say). It wins over the settings file, and
  the page says which variable sets it. It is changed where Workroom is started, not on the page.

## Organizations only hold back

An organization never sets a value: it says the most its projects' agents may do. Say a project is set to let
commands run without asking, and its organization's limit for "Running a command" is "Ask". The project's agents
ask before each command. A project set to "Refuse" stays at "Refuse", because that is stricter than the limit.

The settings an organization can limit are the four rules (changing a file, running a command, a command that only
reads, other tools) and how far agents reach other items (messages, and reading other items' conversations). Network
and folders are not limited by an organization: they stay with this computer and each project.

A workspace of the organization can hold its projects to stricter limits of its own ([agents.md](agents.md#organizations)).
For each limit it sets, the organization chooses: "Workspaces and projects may be stricter", or "The same for everyone"
(`only ask` in its `org.md`). What is the same for everyone cannot be set in a workspace or a project: both show it as set by
the organization, and the levels mark it. A stricter word that one of them has from before still holds, until you press
"Take it out" beside it.

Since a limit only makes things stricter, changing one does not ask you to accept "Before you start" again.

**Who may use an account.** A login is a shared thing, like a credential in a team's vault: each account (on Accounts,
Edit) says which organizations' projects may use it, every one unless you pick some. The form says what uses the
account now (named agents and open items), so you can see what a change touches. An account kept for some
organizations is not offered to the others' projects and their tasks cannot start as it.

## Seeing it

Open a project's Settings tab (beside Tasks and Files), or its settings window. "Where these settings come from" is
first. It says which agent new work runs as, and why. Then it lists only the settings something has changed from
Workroom's defaults, one row each: the setting, its value, and a pill saying where it comes from (This project, This
computer, Set at start, or held back by the organization). Open a row to see its value at each level, left to right,
the one in use raised and a value the organization held back crossed out; a level you can change opens the place where
it is changed. Everything still on Workroom's default is counted and folded, and "How levels work" folds the picture.

Settings (this computer) starts with the same order as a picture, this computer marked, and gives each setting a
chip saying whether its value is Workroom's default, set on this computer, or decided by an environment variable;
Reset puts it back to the default. In a project's settings, each level's chip opens the place where that level is
changed: Settings for this computer, Organizations for the organization, the workspace's form for the workspace, the setting's own row for the project.

## Which agent runs

New work runs as, nearest first: the project's own choice for new tasks, this computer's "New work runs as"
(`agent.default`), then the default login. The default login runs whichever agent program this computer has and you
are signed in to; Workroom does not pick one maker for you. With none, new work waits until you add an agent on
Accounts: a program you are signed in to, an API key, or a model server of your own.

On a task's page, "Why it works this way" (folded, on its panel) says the same for that one task: who it runs as, its
model, thinking and mode (the task's own when it was given one), each rule and the places it may reach, each with the
level it comes from. `GET /api/tasks/N/levels` gives it: the project's `levels`, with the rules as the task's own
organization and the workspaces of the projects it changes hold them, and `task` (`agent`, `model`, `effort`, `mode`, each `in_use` and `from`, and `network`).

Over the API, `GET /api/projects/N/settings` gives the same view as `levels`: `order`, the organization, and for each
setting its `levels` (`builtin`, `computer`, `org`, `project`; none where that level does not set it), `in_use`,
`from` (the level in use) and `held` (whether the organization held it back), plus `new_work`. Where the project names a
workspace, `order` and the `levels` of what it can limit have `workspace` too, `from` can be `workspace`, and `workspace` has
its `id`, its `name` and its `problem` (why it cannot be used, or none). `for_everyone` is on a limit its organization sets for
everyone. On a task, `held_by` names the workspace that holds a value, which can be that of another project the task changes, and
`workspace_notes_of`, in `task`, the workspace whose notes its agent is told (left out for Model only, which is told none).

An item made by another item's workflow (`create_items`) works as the item that made it: its agent, model, thinking
and mode, unless a step of its workflow names an agent.
