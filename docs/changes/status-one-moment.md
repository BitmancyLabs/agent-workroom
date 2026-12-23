- Asking where a task stands (`workroom task show`, `workroom task wait`, `GET /api/tasks/N/status`) just as its
  workflow began to move it could answer "not started" for an item that was about to wait for you, and a wait
  ended there. The answer now says the task is being worked on until the move and what the new step does on
  entering are done.
