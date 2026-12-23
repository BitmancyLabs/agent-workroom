- A project that takes long to build can have a build made ready for its new tasks: give the command that builds it in the
  project's settings, under Check, and an agent's own test runs start from a copy of that build instead of from nothing
  ([ready-build.md](docs/ready-build.md)). Workroom makes it by itself when the project's main version changes, once
  nothing else needs the machine. The project's check never uses it. For contributors: `scripts/quick_check.py --build` is
  this repository's own, and the quick check now builds in `.quick-build/` at the top of the work.
