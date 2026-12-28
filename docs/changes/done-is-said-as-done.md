- `workroom task` says that a thing was done also when Workroom goes away right after it, such as for a restart. `send`,
  `start`, `answer`, `choose`, `move` and the other commands that change a task ended with 1 when they could not read the
  task afterwards, and a script that then tried again sent the message twice or started a second task. They now say what
  was done and that the task could not be read, and end with 0; `--json` has the reason in `not_read`. A `start` still
  ends with 1 where Workroom made the task and refuses to start its agent, and names the task
  ([docs/task-command.md](docs/task-command.md#how-a-command-ends)).
