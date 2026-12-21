- In a plain folder Workroom keeps, keeping a task's work where you and the agent both changed a file asks which
  version to keep of each: yours, the agent's, or both (the agent's is saved beside yours as
  `NAME (agent's version).EXT`). "Undo keeping" on the task's page takes its work back out of the folder, keeps what
  you changed since, and gives the task its work back to keep again later. Over the API: the merge takes `choices`
  and refuses with `api.both_changed`; `POST /api/tasks/N/unkeep`. The page no longer carries the Markdown writer it
  never ran (about 20 KB).
