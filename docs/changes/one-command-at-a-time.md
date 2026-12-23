- The next finished task waits until the project's command after Finish has ended for the one before it, so that command
  never sends out another task's work. When it fails, the line stands still and offers "Run it again" and "Go on
  anyway"; "The next task waits for it" in the project's settings switches this off for a command that takes long, and is
  off for a command that was set before this version. A second command, "Once for several", runs once for all the tasks
  that were finished together: one update of a website or one message instead of one for each. A task finished while it
  runs is in the next run ([docs/architecture.md](docs/architecture.md#the-path-of-a-task)).
