# Where each setting comes from

Workroom has one order for every setting, and the page shows it. Each value passes through these levels, from the
farthest to the nearest. The nearest level that sets a value wins.

| Level | What it is | Where you change it |
|---|---|---|
| Workroom's default | What Workroom does when nobody chose: ask before a change or a command, reach no network | Nowhere: it is the program's own |
| This computer | The settings file, for every project on this computer | Settings, or `workroom config set KEY VALUE` |
| Organization | Limits for every project in it. A limit only makes things stricter | Organizations, Edit, "Limits for every project in it"; or its `org.md` |
| Project | The project's own values | The project's settings, or `workroom config project DIR set KEY VALUE` |

A task then runs with what its project has. Its own choices (which agent, which model, plans first or not) are on
the task's page and in New task.

## Organizations only hold back

An organization never sets a value: it says the most its projects' agents may do. Say a project is set to let
commands run without asking, and its organization's limit for "Running a command" is "Ask". The project's agents
ask before each command. A project set to "Refuse" stays at "Refuse", because that is stricter than the limit.

The settings an organization can limit are the four rules (changing a file, running a command, a command that only
reads, other tools) and how far agents reach other items (messages, and reading other items' conversations). Network
and folders are not limited by an organization: they stay with this computer and each project.

Since a limit only makes things stricter, changing one does not ask you to accept "Before you start" again.

## Seeing it

Open a project's settings. "Where each value comes from" lists each setting with its levels from left to right, the
value in use marked, and a crossed-out value where the organization held one back. Its first line says which agent
new work on the project runs as, and why: the default login, this computer's choice, or the project's own.

Settings (this computer) says under each setting whether it is Workroom's default, set on this computer, or decided
by an environment variable, and Reset puts it back to the default.

## Which agent runs

New work runs as, nearest first: the project's own choice for new tasks, this computer's "New work runs as"
(`agent.default`), then the default login. The default login runs whichever agent program this computer has and you
are signed in to; Workroom does not pick one maker for you. With none, new work waits until you add an agent on
Accounts: a program you are signed in to, an API key, or a model server of your own.

Over the API, `GET /api/projects/N/settings` gives the same view as `levels`: `order`, the organization, and for each
setting its `levels` (`builtin`, `computer`, `org`, `project`; none where that level does not set it), `in_use`,
`from` (the level in use) and `held` (whether the organization held it back), plus `new_work`.
