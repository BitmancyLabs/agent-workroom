- A Finish that a failed check kept out is not forgotten once the task's agent has mended the work, also through its
  workflow or after a check that failed on the pull request: `workroom task wait` then ends with 3, not 0, and `show`
  says that the Finish did not go in, what kept it out, and the command to finish it again (`standing`: `sent_back`,
  with `kept_out`). Your message or an Update ends that ([docs/task-command.md](docs/task-command.md)).
