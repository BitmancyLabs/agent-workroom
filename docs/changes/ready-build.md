- A project that takes long to build can have a build made ready for its new tasks: give the command that builds it in the
  project's settings, under Check, and an agent's own test runs start from a copy of that build instead of from nothing
  ([ready-build.md](docs/ready-build.md)). Workroom makes it by itself in the background when the project's main
  version changes. The project's check never uses it. For contributors: `scripts/quick_check.py --build` is
  this repository's own. It, the quick check and every other build share `target/`, now without debug details
  (CONTRIBUTING.md says how to have them for a debugger).
