- A task that moves to another agent program no longer keeps the old program's model. Removing an account and choosing
  another program for what used it left the task's model, thinking level, list of models and conversation as they were,
  so its next turn said that the agent does not offer the model and that it could not find its conversation. Now every
  way a task can move clears them at once: an account removed, an account that reached its limit (`agent.fallback`), a
  workflow step that hands the task over or gives it back, and an account or project that the settings give another
  program, also when the file is edited by hand or while Workroom is stopped. Between two accounts of the same program a
  task keeps its model and thinking level. A task that is with a step's agent when its own account is removed is moved
  as well, so its workflow no longer gives it back to an account that is gone.
