- Large scratch files no longer fill the computer's memory: what an agent, a check, a setup or a workflow's command
  writes to `/tmp` and `/var/tmp` in its sandbox is kept on the disk now, in a new, closed folder for each sandbox that
  is gone when it ends. An agent's home folder stays in memory, as it may hold keys. When the disk is almost full,
  Workroom stops the sandbox with the most scratch files, clears them and says why. Programs that force each write to
  the disk (a database in `/tmp`) are slower there than they were in memory
  ([docs/architecture.md](docs/architecture.md#scratch-files)).
