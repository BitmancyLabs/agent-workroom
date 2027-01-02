- Agents wait in line when there is no room for them, and start by themselves, in the line's order. Two limits, both off until
  set: how many turns run at once on an account or model server (`agent.turns_at_once`), and on the machine, how many
  run at once (`machine.turns`) and how much memory stays free (`machine.free_memory`). A waiting task says its place
  and what it waits for; it can go first, start now anyway, or be taken out of the line. The line survives a restart.
  Quick chats and a project's coordinator never wait ([docs/agents.md](docs/agents.md#how-many-turns-run-at-once)).
