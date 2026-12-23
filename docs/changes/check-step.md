- A step of a workflow can wait for the project's own check with `run_check` and go on by what it says: `ok`, `failed`,
  or `not-run` when it could not run or is not known to have passed. The next agent is told what the check said,
  `show: [check]` tells it to any other step's agent, a result of older work moves nothing, and one of the same work is
  used again. The wait holds no agent and survives a restart ([docs/workflows.md](docs/workflows.md#the-projects-check-in-a-step)).
