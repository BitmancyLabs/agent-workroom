- A task whose agent was turned off, or whose account was removed, offers the fix where it says so: "Run this task as"
  lists the agents its project offers, and "Run it as this" moves the task there. Its next turn starts a new
  conversation in the same work, and the agent is told so first. Before, the task only sent you to Settings to add the
  account back. `POST /api/tasks/N/runs-as` with `{"runs_as": WORD}` does the same, recorded as `task.runs_as`.
