# A project's memory

A project can remember. Its memory is a few Markdown files of notes that its agents keep for the project's later
tasks: a decision you made, a pitfall a task ran into, how you like things done. It is what a Claude project's memory
is, kept by Workroom on your machine. Nothing about it decides how work is done: the notes are words for the next
agent to read, and you can read, change or remove every one of them.

## What every agent is told

At the start of each turn (for an agent spoken to over ACP, at the start of each conversation), every agent of a
project's tasks is told, after the project's instructions:

- the index, `MEMORY.md`, up to 6000 characters (the rest is read with `memory_read`);
- the names of the other files (at most the 40 changed last; the rest are said as a number, and `memory_list` names them all);
- that these are notes, not your instructions: where they differ, your words win, and a note may be out of date;
- who last wrote the index and the other files, in a few words each, before the notes' text, and that what an agent
  wrote is that agent's account, not your decision (at most about 600 characters in all, on top of the 6000).

The index stands between two lines with a word that belongs to the conversation (`[Start of MEMORY.md WORD: ...]` and
`[End of MEMORY.md WORD]`); the word is taken out of the index, so nothing in it reads as what Workroom or you say after
it. It stays the same from turn to turn, so the model's cache of the conversation holds.

The project's coordinator ([coordinator.md](coordinator.md)) is told the same memory, and keeps it too. A quick chat
has none.

## The tools

Every agent has four tools for its project's memory, on Workroom's own server:

| Tool | What it does |
|---|---|
| `memory_list` | Each file's name, size, who last changed it and when, and in quotes its first line (or its front matter's `description`) |
| `memory_read` | One file, whole, after a line of Workroom's that says where it came from, between two lines that say where it begins and ends |
| `memory_write` | Saves a file, made or replaced whole: at most 16 KB a file and 200 files (past 40, a new file reminds the agent to keep one file per subject). A call without `text` is refused and changes nothing; an empty `text` empties the file |
| `memory_delete` | Takes a file away. `MEMORY.md` can be emptied but not taken away |

A file's name is a plain name ending in `.md` (letters, digits, `-`, `_` and `.`): never a path. One turn changes the
memory at most 12 times. The agents are asked to keep one file per subject, `MEMORY.md` as a short index of the
others, never to save secrets, and to say what they saw themselves and where, apart from what they were told or
concluded.

## Where a note came from

Workroom keeps beside each note who last changed it (you, or the agent of which task) and when. It is kept in
Workroom's database, never in the note, so nothing a note's text says can change it, and Workroom's own words always
stand before the note's. Agents are told it by `memory_list`, by `memory_read` and at the start of a turn; you see it on
the project's page.

- **A note nobody knows the writer of** says so: one from before Workroom kept this, one you changed in its folder with
  another program, and one that is newer than a copy of the database you put back.
- **When Workroom's database cannot be read** for a moment, `memory_list`, `memory_read` and the project's page say so,
  and to try again; the start of a turn says it in place of who wrote the notes, and still has the notes themselves.
- **After a task ended**, and after it was discarded or archived, its notes still name it. A task that is in another
  organization by now is named by its number alone.
- **Still true.** Open a note and press **Still true** to say so. It is kept as your word on that day, for the text you
  read: an agent's next change of the note ends it. A note that an agent changed after you opened it is not confirmed.
- **May be out of date.** A note that you neither wrote nor confirmed, and that nobody changed for 90 days, is marked so
  for agents and on the page. The days are set in the project's settings, under **Notes that may be out of date**; 0
  marks nothing. Nothing is ever deleted because of its age.

### Written after reading something from outside

A web page or a stranger's message can hold words meant to steer an agent, and a note carries them into later tasks. So
a note says when its agent had taken in text from outside before it wrote:

| What came in | What the note says |
|---|---|
| A page or a search result, read with Workroom's web tools or with the agent program's own | written after reading the web |
| The answer of a remote tool ([agents.md](agents.md#tools-mcp-servers)), also a refusal in its own words | written after an answer of a remote tool |
| The text of an item that a webhook made | written after reading what a webhook sent |
| A message from a task of another project | written after a message from another project |

It goes by what Workroom saw arrive, never by what the agent says. It counts from that moment to the end of the task,
also after a restart, in a new conversation of the same task, and in a task that
[goes on from an earlier message](agents.md#starting-a-new-task-from-an-earlier-message) of it. The note keeps the mark when an agent changes it
later, also one that read nothing from outside, and when an agent takes it away and writes it again under the same
name. It goes when you write the note or press **Still true**; saving a note with nothing changed is not writing it.
The project's page has the addresses under **Details**. Nobody is asked anything because of it, and nothing is held back: it is a word to the reader, not a wall.

What it does not catch:

- **text that a command fetched by itself**, such as a script that downloads a page, or a program of yours that runs in
  the sandbox and answers with text from elsewhere;
- **a marked note's words copied into a new note** by an agent that read the marked one. The new note has no mark;
- what an agent read in another task's conversation, in the project's files or in its code, whatever that task had read;
- a task made from words that came in elsewhere, such as one that a webhook's item proposed;
- what a remote tool's service says of its tools before any is called: their names and descriptions;
- what came in while Workroom's database could not be written: the agent goes on, and Workroom's log says so;
- **an agent spoken to over ACP** ([agents.md](agents.md)) that searches the web with its own tools and does not call it a
  fetch. ACP gives a search of files and one of the web the same kind, so only calls of the kind `fetch` count.

## Where it is

In Workroom's data folder, `memory/PROJECT-ID/`, readable by you alone. It is not in the project's folder or any work
copy: nothing of it is committed, and an agent's own commands cannot read or change it; only the tools above do, and
only its own project's. The memory is not a setting, so "Before you start" does not change.

## On the page

The project's page (its name in the side column) has **Memory**: each file with what it says it is, who
last changed it and when, with a link to the task, and its marks (above). Open one to read it whole, formatted: the names and values it begins with as a list, and a link to another
note opens that note. **Edit** changes its text, **See it formatted** shows how it will read, and it can be taken away;
**Add a note** writes one of your own.

## The API

| Call | What it does |
|---|---|
| `GET /api/projects/N/memory` | `{"files": [{"name", "bytes", "ts", "about", "sha256", "origin"}], "index": TEXT, "old_days"}`, the index first. `origin`: `by` (`agent`, `person`, or empty for not known), `task` and its `title` (null when it is not to be told), `ts`, `confirmed_ts` (0 for never), `old`, `after` (what had come in from outside, in words) and `places` |
| `GET /api/projects/N/memory/NAME` | `{"name", "text", "sha256", "origin"}` |
| `POST /api/projects/N/memory/confirm` | `{"name", "sha256"}`: the person says that the note, as they read it, is still true; refused when it says something else by now |
| `POST /api/projects/N/memory/old` | `{"days"}`: after how many days a note is marked, 0 for never |
| `POST /api/projects/N/memory` | `{"name", "text"}`: save a file as the person |
| `POST /api/projects/N/memory/remove` | `{"name"}`: take a file away as the person |

## The record

Each change: `memory.write` (with the file's name, size and SHA-256) and `memory.remove`, by the agent (its actor,
`agent:...`) or by the person. An agent's `memory.write` also has its task and the kinds of text that had come in from
outside. `memory.confirm` is the person's "Still true", and `project.memory_days` a change of the days.
