- A project's check can run in its own CI on GitHub instead of on this machine: turn on *Run it in the project's CI
  on GitHub* in the project's check settings. Workroom pushes each commit to check, as you, to `workroom-check/TASK`,
  waits for its GitHub checks and reads a failed job's log; a failure goes back to the agent as a local one does. The
  project's CI must run on pushes to `workroom-check/*` branches.
