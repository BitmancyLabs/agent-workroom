- When a project's check does not pass and took much longer than the last time the same command passed in that project (at
  least twice as long, and at least a minute more), Workroom says so in one sentence: "This check took 6 minutes; the
  last time it passed it took 2". One that was ended at its time limit says that first. It stands on the task's page, in
  `workroom task show` and in what the agent is told of the failure. Not said of a check that runs in the project's CI,
  whose length is mostly waiting for another machine, nor of a task that changes several projects.
