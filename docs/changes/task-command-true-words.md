- `workroom task` says more exactly what is so: `send` says that a message waits for the agent and when it is read at the
  latest, a `start` that got no answer says that whether the agent started is not known (`"agent_started": null` with
  `--json`), and an empty step or word, or a step that changed meanwhile, is refused in the command's own words. `--again`
  is named only where it would be taken.
