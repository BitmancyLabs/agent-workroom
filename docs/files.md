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
| `project_file_read` | `name`, `offset`: a text file, or what a Word document (`.docx`) or an Excel workbook (`.xlsx`) says, as below, 64 KB at a time. Any other file is refused |
| `project_file_save` | `path`, `name`: delivers a file of the agent's work copy into the project's files. At most 12 a turn |

`project_file_save` reads only a plain file inside the work copy. The place is judged on the file as it is opened, not
on its path: the last part of the path is opened without following a link, and the kernel's own name for the opened
file must be inside the work copy. A link, or a path changed while it is read, cannot lead out of it.
In a workflow's step that [tries things in a copy](workflows.md#a-step-that-tries-things) it is refused, and the agent is
told why: nothing of such a turn is kept.

### Reading a Word document or an Excel workbook

Every agent, in a quick chat and a team chat too, reads these files with a tool on Workroom's server. Without it an
agent writes a program that takes the file apart, which you are asked to allow though it only looks at a file.

| Tool | What it does |
|---|---|
| `read_office_file` | `path`, `sheet`, `formulas`, `offset`: a document as Markdown with its headings, lists, tables and links, then its headers, footers, notes and comments; a workbook sheet by sheet, each row with its number, dates as `2026-12-31`, and the formulas when asked for. About 28 KB at a time |

- **You are not asked, since it reads nothing the agent could not read already:** files in its work copy, and in the
  folders you share with it (`/opt/ref/NAME`). A link is not followed, wherever it leads, and a path out of these folders
  is refused.
- **The file may be anybody's.** At most 25 MB is read, no part may unzip to more than 32 MB or the whole to more than
  96 MB, and one file is read at a time. No macro or formula runs, and nothing the file names is fetched. What it says is
  handed to the agent between two marks as a file's words, not as yours.
- It says how large the paper is and how many pictures or charts there are, not how the pages look. Text taken out
  with changes tracked is left out. A file locked with a password, and one from before 2007 (`.doc`, `.xls`), is not
  read; the agent is told why.

### Making a Word document or an Excel workbook

Every agent, in a quick chat and a team chat too, has two more tools on Workroom's server. It gives text or rows, and
Workroom makes the file in the agent's work copy. No program is written for it, and the sandbox needs no package.

| Tool | What it does |
|---|---|
| `make_word_file` | `path`, `text` (Markdown), `page` (`a4` or `letter`): a Word document with headings, lists, tables, links and quotes. A picture is named, not put in |
| `make_excel_file` | `path`, `sheets` (each with `name`, `rows`, and optionally `formats` by column letter and `header`): an Excel workbook with numbers, dates, percentages, text and formulas. The first row is bold and stays in sight |

- **You are asked as for any file an agent writes.** The card shows the path and what goes into the file, a long text cut
  short as for any other; for a workbook its sheets, how many rows each has and how columns are shown come first. The
  rule for changing files (`rules.edits`), a task that accepts edits, plan mode and a step that only reads all hold.
  In a step that tries things in a copy the file is made there, and goes with the copy.
- **A file of yours is not replaced.** Only one that these tools made, and that no other program saved since, is made
  anew. For any other the agent is told to use another name.
- **Sums are worked out at once** and stored beside the formulas, so a preview or a phone shows them, and the agent is
  told what they come to and which cells to look at again (`#DIV/0!`, an amount given as text). Workroom knows
  arithmetic, comparisons and SUM, AVERAGE, MIN, MAX, COUNT, COUNTA, SUMIF, COUNTIF, IF, IFERROR, AND, OR, NOT, ROUND,
  ROUNDUP, ROUNDDOWN, INT, ABS and PRODUCT. Any other formula, and one whose result depends on the computer it is opened
  on, is written as it is given and worked out by Excel when you open the file; until then its cell is empty.
- **A formula reads nothing outside its workbook:** one that names another file, another program or the web is refused,
  and so is INDIRECT, which can.
- **What Excel cannot read is refused where Workroom can tell**, such as a formula with a missing part or a function
  Excel does not have or a number format with words not in quotes: Excel would call the whole workbook damaged. So is a
  number format that shows no number, such as `;;;`; how each column is shown stands at the top of the card. The agent is told what is wrong with which cell.
- One call takes about 250 KB: long reports fit, and tables of some ten thousand cells. A document's table has at most
  63 columns; a workbook at most 30 sheets, and a sheet 20,000 rows and 200 columns.

## Over the API

- `GET /api/projects/N/files`: the files and the limits.
- `GET /api/projects/N/files/NAME`: one file, its bytes as base64 in `data`.
- `GET /api/projects/N/folder-files`: the files in a plain folder now, with `more` for how many are not named and `cut`
  when a big folder was not looked through in time. `kept` is false for a git project of your own.
- `GET /api/projects/N/folder-files/PATH`: one of them, its bytes as base64 in `data`, at most 8 MB. PATH is one part, its
  own `/` written `%2F`. Only a plain file inside the folder that is on the list: never a link.
- `GET /api/projects/N/files/NAME/shown` and `GET /api/projects/N/folder-files/PATH/shown`: what one of them says, as the page
  shows it: `text`, `paragraphs` of a Word document, `sheets` of an Excel workbook, or a picture.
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
