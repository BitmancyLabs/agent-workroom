- **When several jobs fail in a project's CI on GitHub**, the task's agent is sent the lines of the one that failed
  first. Before, it was the newest one, in many projects a last job that only says that another failed, so the agent
  had the name of the failed test but not what it said.
