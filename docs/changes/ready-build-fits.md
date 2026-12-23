- A new task gets the ready-made build it can use, also when the project's main version changes before its first test run.
  Before, a build made from a version with a new file was of no use to the tasks already at work, and they built everything
  from nothing after copying it in vain. Now they are given the one before it. Where no build fits, the conversation says
  why ([ready-build.md](docs/ready-build.md)).
