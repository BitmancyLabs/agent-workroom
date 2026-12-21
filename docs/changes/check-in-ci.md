- A project's check can run in its own CI on GitHub instead of on this machine: turn on *Run it in the project's CI
  on GitHub* in the project's check settings. Workroom pushes each commit to check, as you, to `workroom-check/TASK`,
  waits for its GitHub checks, reads a failed job's log and deletes the branch; a failure goes back to the agent as a
  local one does. There the agent's code runs outside the sandbox, with the network, so give those branches no
  secret; a commit that changes `.github/` is not pushed. The project's CI must run on pushes to `workroom-check/*`
  branches.
