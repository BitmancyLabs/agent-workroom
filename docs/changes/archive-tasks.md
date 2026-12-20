- A task can be archived, as a session can in Claude Code: the Archive button on its line in the side column (shown on
  hover) or in the task takes it out of its project's list, and nothing else changes. Its work copy, branch and
  conversation stay, a turn that runs goes on, Needs you, the Board and the search still show it. "Archived (N)"
  under the project lists the archived tasks, Unarchive (or Undo on the note) puts one back, and a message you send
  it brings it back too. `POST /api/tasks/ID/archive` with `{"archived": true}` or `false` does the same; each is a
  `task.archive` or `task.unarchive` entry of the record.
