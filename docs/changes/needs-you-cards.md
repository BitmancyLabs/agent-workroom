- Needs you uses the page's whole width, in three groups: "Waiting for your answer", "Your turn" and "Suggested tasks",
  each with its count, and "Running now" beside them on a wide page. Its cards are redrawn, and are the same on the
  Overview and in a task: what it is, its project and how long ago, where it came from (the task's name opens it), and
  the buttons in one row at the bottom. Long text shows its first lines with Show all, and nothing scrolls inside a card.
  A proposal's text is drawn as Markdown. A held message is shown whole: `held_messages` in `GET /api/state` no longer
  cuts its text at 600 bytes, and a request for a tool no longer shows only its first 300 characters.
