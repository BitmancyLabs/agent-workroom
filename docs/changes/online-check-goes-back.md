- In a project whose finished work goes online as a pull request, a check that fails there now goes back to the agent by
  itself, as one that fails at Finish does: to the step your workflow names for `failed`, or to the task's own agent, as
  many times in a row as the project allows. The agent gets what the failed check wrote. You read which check failed and
  that the agent has it, and the next Finish adds what it mended to the same pull request. Where Workroom cannot give it
  to the agent, the task waits for you as before and says why ([docs/workflows.md](docs/workflows.md)).
