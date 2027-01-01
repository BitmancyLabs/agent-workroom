# Team chats

A team chat is one conversation between you and two to six named agents of one organization. You write to all of
them, or @mention the ones you want; they answer one at a time, and each can ask a teammate by @mentioning it.
Workroom decides nothing else for you: a team chat has no roles, no order of work, and no review. What the agents
do with each other's words is up to them and to you.

## How a round goes

1. You write a message. It goes to the agents it @mentions by their handle (`@writer`, the id of the agent's file),
   in the order it names them. A message that names nobody goes to every agent, in the order you picked them when
   you made the team chat. A message with an @handle that nobody in the team chat has is refused, and nothing is
   said; the refusal names every such handle. An @word reads as a handle when an agent's id could be it (lowercase
   letters, digits and `-`); one that goes on as a path or a dotted name (`@types/node`, `@example.org`), and
   anything in `code` between backticks, is no handle and is sent as it is. `@writer-` names the agent `writer-`
   when there is one, else `writer`.
2. The first agent in line answers. It is told who is in the team chat, everything said since it last spoke (by you
   and by its teammates; the newest 24,000 characters when that is more, with your newest message and your newest to it
   whole all the same, and a word where others are left out), and that it can ask a teammate by
   @mentioning it. Its answer goes into the team chat. Each line it is told is between marker lines with a word drawn
   for that telling, and it is told that only a line marked as yours is yours: a teammate that writes a line as
   yours, or as another teammate's, never saw the word, so its words stay inside its own markers. That is a label,
   not a wall: an agent that reads another agent's words can still be led by them.
3. Each teammate its answer @mentions joins the end of the line, once. The next in line answers, and so on. Only
   an answer that finished counts: a turn that failed, or that was stopped in the agent's own chat, is said in the
   team chat to have ended without an answer, and asks nobody. An agent whose own chat was discarded leaves the line,
   and the team chat says so.
4. The round ends when nobody else was asked ("Settled"), when you press **Stop** (the answer being written is
   stopped, and nobody else is asked), or after 12 answers to one message of yours. Write again to go on.

Only one agent of a team chat answers at a time, so each one reads what the one before it said.

## The team's files

The agents of a team chat share one set of files. Before an agent answers, its folder gets what the last one left, so
the next one opens and goes on with the plan the first one wrote. Each agent is told so, and names in its answer the
files it wrote; the page shows them under the answer too.

**Files** in the team chat's head lists them all as they are now, at most 200. You open one there (a document, a table, a
picture or plain text shows as such), **Save** it on the device you are at, or **Put in a project…**: a copy goes into the
folder of a project that is a plain folder (one Workroom keeps the history of). When the folder has another file of that
name, nothing is put until you choose to keep both or to replace it, and **Undo** right after takes it all back. A
project with a repository of its own takes no files this way: a task does the work there. A quick chat's Files tab has the
same Save and Put in a project.

- If you had an agent change a file in its own chat while the team changed the same lines, the team's keeps its name and
  the agent's is put beside it, as `plan (Writer).md`. Changes to different lines of a text come together in one file.
  Where one has a file and the other a folder of the same name, one of the two gets whose it is in its name.
- An agent that cannot be brought up to the team's files answers with the ones it has, and the team chat says so. The team
  keeps its files. What an agent had written when you pressed Stop is the team's too.
- Hidden files (the name, or a folder's, begins with a dot), links, and files that programs take as instructions or
  settings by themselves (`AGENTS.md`, `CLAUDE.md`, `package.json`, `NAME.config.ts`, any `.toml`, `.ini`, `.cfg`, `.conf` and
  the like) stay with the agent that wrote
  them. They are not in the list, and are not handed to the next one: with them, one agent could change what another's
  program does. That goes by the names Workroom knows; a program you add yourself may read others. A
  teammate's other files can still lead an agent that reads them, as its words can.
- A file you attach to a message goes to the agents that message is for, and stays with each of them until its chat is
  discarded. The others see its name only.
- A team chat made before Workroom had this shares what its agents have from your next message on.

## The project it is about

A team chat can be about a project of its organization: pick it when you make the team chat, or later with the button in
its head. A new one then lists only the agents that project may use, and says how many are for other workspaces. Then each of its agents reads the project's folder, read-only, from its next answer on, so the brief you put there
is the brief all of them have; none has to ask for it. They are shown the folder as it is on this computer, with
everything in it, and can change nothing there. What they make is the team's, and you put it into the project with
**Files**, which offers that project first. Pick another project, or none, and they stop reading
the first one's from their next turn. The same goes for a project you archive or move to another organization: its team chats
are about no project until it is back. In the agents' sandbox the folder is `/opt/ref/project`,
and each is told so when its turn comes. An agent's own chat lists it under Details, where it has no **Stop sharing** of its
own; over the API it is the row with `"id": 0` and `"by": "room"`.

An agent that needs another folder asks for it ([shares.md](shares.md)), and the request shows in the team chat. **Allow
for the whole team** lets every agent of the team chat read it, **Only for this agent** the one that asked. That one then
goes on in the team chat, so the others read what comes of it.

## Where the agents run

Each agent of a team chat speaks in a quick chat of its own, which belongs to the team chat and is not listed with
the quick chats. So it runs as every quick chat does: in the same sandbox, behind the same proxy, under the same
rules, and its asks for permission come to Needs you. They show in the team chat too, with the same answers as in
the agent's own chat: while one waits, the team chat says that agent waits for you, not that it is answering. The
team chat's page links to each agent's own chat. You can
write to that chat directly; that is a conversation with that agent alone and adds nothing to the team chat. While
the agent is busy there, the team chat waits for it.

A team chat is made with agents that can be used now: one whose file has a problem, or whose account this machine
does not have, is refused, and nothing is made.

If Workroom stops while an agent answers, the team chat says that answer was lost when Workroom starts again, and
goes on with the next in line. A team chat that was waiting for an agent busy in its own chat goes on too.

## The record

Making a team chat (`room.make`: its name, organization, project, agents and their chats), what it is about from then on (`room.project`), each message of yours
(`room.say`), each answer (`room.turn`: which agent, which turn, how it ended, how long the answer was), and a stop
(`room.stop`) are entries of the record. The turns themselves are recorded as every turn is, in each agent's chat.

## The API

| Call | What it does |
|---|---|
| `GET /api/rooms` | The team chats, newest first: name, organization, agents, whether an agent answers now |
| `POST /api/rooms` | Make one: `{"agents": ["ID", ...], "org": "ORG", "name": "...", "project": N}` (name, organization and project optional) |
| `GET /api/rooms/ID` | One team chat: its agents (each with its chat, where it stands, whether it waits for you), what was said (an answer with the `files` it wrote), who answers now and who is next, and its files (`files`, `more_files`) |
| `POST /api/rooms/ID/say` | Write to it: `{"text": "..."}`, at most 16,000 characters |
| `POST /api/rooms/ID/stop` | Stop the round |
| `POST /api/rooms/ID/project` | Say which project it is about: `{"project": N}`, or null for none |
| `POST /api/rooms/ID/shares/SHARE/allow` | Let the agent that asked read a folder: `{"folder": "/path"}`, or with `"all": true` every agent of it |
| `GET /api/rooms/ID/file?path=PATH` | One of its files as the page shows it |
| `GET /api/rooms/ID/file/whole?path=PATH` | The same file whole, its bytes as base64 in `data`, at most 25 MB. `&at=COMMIT`: as it was at a commit you looked at (`files_at`) |

## How it compares

Group chats with several agents are common now. Most products give the conversation to a manager agent that picks
who speaks next (a "group chat manager" or a "supervisor"). Workroom keeps that choice with you and with the
agents' own @mentions, in the order they were made, so nothing about who speaks is decided by a model you did not
pick. A workflow you write is still the way to give work a fixed order ([workflows.md](workflows.md)).
