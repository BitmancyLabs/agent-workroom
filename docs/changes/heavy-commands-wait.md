- Heavy commands wait for each other, so that several agents do not fill the machine: a project's check, its
  setup and the command that writes files again, a check an agent runs, and a workflow's command. While one goes, the
  next starts only when enough memory is free (a quarter of the machine's, at most 8 GB, unless you set
  `machine.command_memory`), and, when you set `machine.commands`, when fewer than that many go. The rest start by
  themselves, oldest first; the task says what waits and for what, as `workroom task finish` and `update` do, and its
  agent goes on with other work ([docs/agents.md](docs/agents.md#heavy-commands-wait-for-each-other)).
