- A task that waits says its own reason, on the page and in `workroom task`. One whose turn was held back for a restart
  of Workroom, or cut by it, said that it was resting until its account's usage limit resets. It now says that Workroom
  is restarting or was restarted (for an update, where it was one) and that the task goes on by itself. A task that
  waits for "Before you start" to be accepted names that, and one whose start was refused, by a budget or a paused
  project, says what refused it and when Workroom tries again. The usage limit is named only when the account has
  reached it. For scripts, `standing` has three new words: `restarting`, `starts_later` and `before_you_start`, at which
  `workroom task wait` ends with 3; a task with only a message that waits for a restart or a reset is no longer `ready`.
