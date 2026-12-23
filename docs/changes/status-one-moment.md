- Asking where a task stands (`workroom task show`, `task list`, `task wait`, `GET /api/tasks/N/status`) just as
  it was moved to another step, by you or by its workflow, could answer "not started" for a task that was about
  to wait for you, and a wait ended there. The answer now says the task is being worked on until the move and
  what the new step does on entering are done.
