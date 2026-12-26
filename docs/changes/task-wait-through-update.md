- `workroom task wait` waits through an update that changes the database. While Workroom copied its data first and said
  that it is being brought up to date, the wait ended at once with exit code 1, which a script reads as "the task went
  wrong". It now goes on until the task can be read again. Where `--timeout` runs out meanwhile, it ends with 4
  ([docs/task-command.md](docs/task-command.md#how-a-command-ends)).
