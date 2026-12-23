# A project's memory

A project can remember. Its memory is a few Markdown files of notes that its agents keep for the project's later
tasks: a decision you made, a pitfall a task ran into, how you like things done. It is what a Claude project's memory
is, kept by Workroom on your machine. Nothing about it decides how work is done: the notes are words for the next
agent to read, and you can read, change or remove every one of them.

## What every agent is told

At the start of each turn (for an agent spoken to over ACP, at the start of each conversation), every agent of a
project's tasks is told, after the project's instructions:

- the index, `MEMORY.md`, up to 6000 characters (the rest is read with `memory_read`);
- the names of the other files;
- that these are notes, not your instructions: where they differ, your words win, and a note may be out of date.

The project's coordinator ([coordinator.md](coordinator.md)) is told the same memory, and keeps it too. A quick chat
has none.

## The tools

Every agent has four tools for its project's memory, on Workroom's own server:

| Tool | What it does |
|---|---|
| `memory_list` | Each file's name, size and first line (or its front matter's `description`) |
| `memory_read` | One file, whole |
| `memory_write` | Saves a file, made or replaced whole: at most 16 KB a file and 40 files |
| `memory_delete` | Takes a file away. `MEMORY.md` can be emptied but not taken away |

A file's name is a plain name ending in `.md` (letters, digits, `-`, `_` and `.`): never a path. One turn changes the
memory at most 12 times. The agents are asked to keep one file per subject, `MEMORY.md` as a short index of the
others, and never to save secrets.

## Where it is

In Workroom's data folder, `memory/PROJECT-ID/`, readable by you alone. It is not in the project's folder or any work
copy: nothing of it is committed, and an agent's own commands cannot read or change it; only the tools above do, and
only its own project's. The memory is not a setting, so "Before you start" does not change.

## On the page

The project's page (its name in the side column) has **Memory**: each file with what it says it is and when it
changed. Open one to read it whole, formatted: the names and values it begins with as a list, and a link to another
note opens that note. **Edit** changes its text, **See it formatted** shows how it will read, and it can be taken away;
**Add a note** writes one of your own.

## The API

| Call | What it does |
|---|---|
| `GET /api/projects/N/memory` | `{"files": [{"name", "bytes", "ts", "about"}], "index": TEXT}`, the index first |
| `GET /api/projects/N/memory/NAME` | `{"name", "text"}` |
| `POST /api/projects/N/memory` | `{"name", "text"}`: save a file as the person |
| `POST /api/projects/N/memory/remove` | `{"name"}`: take a file away as the person |

## The record

Each change: `memory.write` (with the file's name, size and SHA-256) and `memory.remove`, by the agent (its actor,
`agent:...`) or by the person.
