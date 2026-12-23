- Finished tasks no longer wait for you to finish them one by one: press Finish on each, and they go into the project
  one after the other by themselves. A task with others ahead says "In line to finish: 2 ahead of it", with "Let it go
  first" and "Take it out of the line"; one whose check still runs waits for it. One that clashes, changed since you
  read it or fails its check leaves the line with the reason, and the next one passes it. A message, Stop or Discard
  takes a task out; a paused project's line stands still. Every place survives a restart, and work that was cut half way
  goes in once. `workroom task finish` ends with 0 when the task is in line, and `workroom task wait` returns when the
  work is in, or with 3 when it was sent back (`standing`: `line_to_finish`, `sent_back`). With nothing ahead, Finish is
  as before, but for one thing: it is refused while the project folder has staged changes, which could go into the
  task's commit until now ([docs/architecture.md](docs/architecture.md#the-path-of-a-task)).
