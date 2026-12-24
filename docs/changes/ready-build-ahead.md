- In a project that has a build made ready for its new tasks, an agent's first test run hardly waits any more. Workroom
  used to copy the ready-made build when that run began, and with a big build on a busy disk the agent waited a minute or
  more. Now the copy is made quietly in the background while the agent is still reading, without slowing down anybody
  else's work. Only tasks that are likely to run a test get one early, a task that ends without one gives the space back,
  and none is made when the disk is short of room. Commands that only look at something, such as a list of files, now
  start at once. The ready-made build itself is smaller, because leftovers that were never read are cleared out of it.
  Should it ever get damaged, no task fails for it: Workroom notices, says so, and makes a new one
  ([ready-build.md](docs/ready-build.md)).
