- Agents no longer wait in line for ever for memory that other programs hold: while none runs on this machine, the first
  in line starts however little is free (`machine.free_memory`). A limit by number holds as before. A task that has
  waited for memory for more than ten minutes says once how much must be free, how much the computer reports as free,
  and where the setting is. Two other ways the line could stand still are gone: a place kept for a message that does not
  go by itself, and one held by a turn a restart cut while its account rests
  ([docs/agents.md](docs/agents.md#how-many-turns-run-at-once)).
