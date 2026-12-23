- When two unfinished tasks of a project have changed the same file, Workroom says so early: once in both conversations,
  in both tasks' Details, and to each agent at the start of its next turn, if it may see the other task. Nothing is held
  up. A task can be made with the files it is to change (`changes`), which other agents see in `list_peers` and a
  coordinator in `project_status`, along with what each task has changed so far; a coordinator that makes a task that
  overlaps with open ones is told so. A project can turn it off in its settings
  ([docs/links.md](docs/links.md#tasks-that-change-the-same-file)).
