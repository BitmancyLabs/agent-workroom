- A project's setup that took little the last times no longer waits like a big command: it needs only a little more
  memory than it held, takes none of the places of `machine.commands`, and goes past bigger commands that wait. As many
  small ones go at once as big ones. An unknown, changed or grown setup waits as before, and
  `machine.command_memory`, when you set it, holds for every command
  ([docs/agents.md](docs/agents.md#heavy-commands-wait-for-each-other)).
