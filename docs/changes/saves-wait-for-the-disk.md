- When the disk is very busy, Workroom now waits up to half a minute for a save instead of refusing after five seconds
  with "database is locked", and the page says "Still working on it" when an answer takes longer than a few seconds.
  The end of an agent's turn is tried again until it is saved; before, one that could not be saved was passed over,
  and the task looked as if it still worked. `GET /api/health` has a new check, `work:saved`, that names whatever is
  not saved.
