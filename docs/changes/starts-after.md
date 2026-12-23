- A task can start by itself once other tasks of its project are finished, with their work in its copy of the project:
  **Starts after** in a task's Links, `workroom task start --after 12,13`, or `after` of the coordinator's `start_task`.
  Until then it runs nothing and says what it waits for; it goes on waiting after a restart. When one of the others is
  discarded it says that it does not start by itself any more. You can start it at any time. A link made without asking
  for this means what it did ([docs/links.md](docs/links.md#starting-after-other-tasks)).
