- **Start begins the workflow.** On a workflow whose first step does nothing by itself (a To do column), a task that was
  started ran its agent once in that step, and the steps after it, a review among them, never came. Now the task goes to
  the first step that starts its agent, whether you start it, `workroom task start`, a coordinator, a proposal's Start
  or the end of a task it waited for. A coordinator is no longer told that a task could not start when its workflow had
  begun it already. `workroom task start --workflow NAME` picks the workflow.
