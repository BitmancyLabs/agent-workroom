- A task's page and the board no longer show an item for a moment as at rest in a new step and waiting for
  nobody, when they read it just as its workflow moved it there: until what the new step does on entering (asking
  you, starting its agent) has happened, the item is shown as being acted on by its workflow. The same holds for
  what `GET /api/tasks/N` and `GET /api/board` answer.
