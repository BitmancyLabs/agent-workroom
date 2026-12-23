- Agents in projects that have to be built wait less. When a task's copy of the project had an empty folder where the
  build goes, made in passing by some tool, Workroom took it for the task's own work and threw away what the task's test
  runs had built, so every test run built everything from nothing. An empty folder no longer counts: each run goes on from
  what is there and builds only what changed. And when a ready-made build cannot be used, the conversation no longer
  calls every such run the task's first one ([ready-build.md](docs/ready-build.md#if-your-build-tool-builds-everything-again)).
