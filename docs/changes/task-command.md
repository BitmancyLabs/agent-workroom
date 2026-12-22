- `workroom task` starts, lists, shows, waits for, answers, updates and finishes tasks from a terminal or a script,
  with `--json` for programs and an exit code that says how a wait ended
  ([docs/task-command.md](docs/task-command.md)). Behind it, `GET /api/tasks` and `GET /api/tasks/N/status?wait=S` say
  where tasks stand. The answer to making a task says which agent will run it (`runs_as`, `runs_as_name`), and a change
  refused because it is not sent as JSON is told what to send.
