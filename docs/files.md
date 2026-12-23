# A project's files

As a Claude project's Context tab holds them, a Workroom project has files: what you add for every task of the project
to read (a brief, a spreadsheet, notes), and what its tasks deliver (a report, a summary, an export).

## Where they are

In Workroom's data folder, one folder per project (`files/PROJECT-ID/`), outside every sandbox and every work copy.
Nothing of them is committed, and an agent's own commands cannot read or change them: the folder is not bound into
the sandbox, and only the tools below reach it, and only for that project. A link or a folder put there by hand, or a
file Workroom did not add, is left out.

At most 8 MB a file (it is sent whole in one request), 200 files and 200 MB a project. Names are plain file names:
letters, digits, spaces, `-`, `_` and `.`, at most 120 characters, never a folder.

## On the page

The project's page has a **Files** tab beside **Tasks** (`#project/ID/files`). **Add files**, or a drop on the list,
adds files; each row says who added it (you, or the task it came from, which it opens), and has Download and Take it
away. A file of the same name is replaced.

For a plain folder (one Workroom keeps the history of) the tab first shows **In the folder**: the files that lie in the
project's folder now, newest first, at most 200, each with Download, so what a task brought there opens on any of your
devices. What the tasks' copies leave out is not listed. You add and change these in the folder itself, and every task
starts with a copy of them. Files that agents made in a team chat or a quick chat go in there from the chat, with
**Put in a project…** ([team-chats.md](team-chats.md)).

## For agents

Every agent of the project, its coordinator too, given Workroom's own server (as for the memory, [memory.md](memory.md))
is told the files' names at the start of each turn and has three tools:

| Tool | What it does |
|---|---|
| `project_files` | Each file: its name, size, whether it can be read as text, and who added it |
| `project_file_read` | `name`, `offset`: a text file, or what a Word document (`.docx`) or an Excel workbook (`.xlsx`) says, without its layout, 64 KB at a time. Any other file is refused |
| `project_file_save` | `path`, `name`: delivers a file of the agent's work copy into the project's files. At most 12 a turn |

`project_file_save` reads only a plain file inside the work copy. The place is judged on the file as it is opened, not
on its path: the last part of the path is opened without following a link, and the kernel's own name for the opened
file must be inside the work copy. A link, or a path changed while it is read, cannot lead out of it.

## Over the API

- `GET /api/projects/N/files`: the files and the limits.
- `GET /api/projects/N/files/NAME`: one file, its bytes as base64 in `data`.
- `GET /api/projects/N/folder-files`: the files in a plain folder now, with `more` for how many are not named and `cut`
  when a big folder was not looked through in time. `kept` is false for a git project of your own.
- `GET /api/projects/N/folder-files/PATH`: one of them, its bytes as base64 in `data`, at most 8 MB. PATH is one part, its
  own `/` written `%2F`. Only a plain file inside the folder that is on the list: never a link.
- `POST /api/projects/N/folder-files` with `{"room": N}` or `{"task": N}` (a team chat or a quick chat) and
  `{"files": ["PATH", ...]}`: puts copies of that chat's files into a plain folder, at most 200 and 100 MB at once, 25 MB
  each; `"head"` names the commit they are taken from (the one you looked at). `put` names where each is now and `commit` is what
  undoes it. When the folder has other files of these names, nothing is put and `taken` names them; ask again with
  `"there": "beside"` or `"replace"` and those names in `"asked"`. A file of a name not in `asked` is asked about again.
- `POST /api/projects/N/folder-files/undo` with `{"commit"}`: takes them out again, and brings back what they replaced.
- `POST /api/projects/N/files` with `{"name", "data"}` (base64): add or replace a file.
- `POST /api/projects/N/files/remove` with `{"name"}`: take one away.

## In the record

`file.add` (with the SHA-256 of the bytes, and the task when an agent delivered it) and `file.remove`, by the person or
the agent. `folder.put` (from which chat, and the files) and `folder.take_out` for files put into a plain folder. Not a setting: "Before you start" does not change.
