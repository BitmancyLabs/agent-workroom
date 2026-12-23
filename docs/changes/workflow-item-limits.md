- A workflow can limit how much it has under way, in each project: `max_items: N` on a step, and
  `stop_new_when_waiting: N` at the top of the file, which starts nothing new while N items wait for you. Items over a
  limit wait where they are, say why and in which place, and go on by themselves, also after a restart; what you do by
  hand always goes through. The board says "2 of 3" on a step with a limit, and the editor has a field for each. Neither
  is on unless you set it, and a workflow without them runs as before
  ([docs/workflows.md](docs/workflows.md#how-much-is-under-way)).
