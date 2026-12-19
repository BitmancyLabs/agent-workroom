- An agent at work can now read what other tasks did, read-only: `list_sessions`, `read_session` and
  `search_sessions` on Workroom's own server give it the conversations, record entries and summaries of the other
  items of its project and of its goal (finished ones too), so a task asked to look into another task's run no
  longer says it cannot see it. The new setting `sessions.reach` (`goal` by default, or `project`, `family`, `off`)
  sets which items; each read is a `session.read` entry of the record, a token in the words is taken out, and what
  is read is marked as another task's words, not instructions. "Before you start" names the setting, so it asks
  once more after the update.
