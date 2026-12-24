- A workflow's command that waits for its place on this machine is not lost by a restart of Workroom: it runs once
  afterwards, and its list goes on from there. While it waits, a stop, a move, an outcome or a message takes its place, and
  what you wrote before goes along. A command that a restart cut in the middle runs again by itself only where its step
  says `run_again_after_restart: true` ("Safe to run again if Workroom restarts in the middle" in the step's panel);
  otherwise its task waits for you, says that nobody can tell how much was done, and a notification names it ([docs/workflows.md](docs/workflows.md)).
