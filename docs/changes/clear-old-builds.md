- A task whose copy of the project had grown too big for a sandbox (4 GB, or 200,000 files), mostly by its agent's
  builds, no longer refuses every message and Update. Workroom makes the copy smaller in steps and stops as soon as it
  fits: first it deletes caches that only make the next build quicker (cargo's `incremental`, the Python tools'), then
  it moves whole build folders aside, the biggest first. The conversation says what went. A folder moved aside is kept
  for a day, or until the task ends, with a button to put it back (`POST /api/tasks/ID/put-back`). Only what git
  ignores and a known tool makes again with no network goes by itself: never downloads, an app's own files, or results
  and notes saved in a build folder. When that is not enough, or the disk is short of room, the conversation says in
  everyday words what is too big and what to do, with a button to remove each big part that is not the project's own
  (`POST /api/tasks/ID/clear`). Your own files are never cleared, whatever a folder is called: you are told which are
  the biggest and to move them out of the project folder, or to add a smaller folder. Start the agent, pressed again
  after a start that failed, now begins from the project's newest files. An agent whose `run_check` is refused for the
  same reason is told which build folders are big.
